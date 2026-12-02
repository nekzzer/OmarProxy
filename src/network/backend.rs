use super::{
    client_profile::{ClientProfile, Kind},
    command_tree::{self, ClientRegistries},
};
use crate::ui::hud;
use crate::{
    commands::CommandHandler, connect, packet_handler as ui, player::PlayerManager, protocol::*,
};
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::{io::Cursor, sync::Arc, time::Duration};
use tokio::{
    net::{
        tcp::{OwnedReadHalf, OwnedWriteHalf},
        TcpStream,
    },
    sync::RwLock,
    time::timeout,
};

pub async fn relay(
    mut reader: OwnedReadHalf,
    mut writer: OwnedWriteHalf,
    backend_target: (TcpStream, String),
    wire: (i32, i32),
    pm: Arc<RwLock<PlayerManager>>,
    auth: &crate::accounts::Session,
    client_profile: &mut ClientProfile,
) -> Result<(TcpStream, BytesMut)> {
    let (mut compression, mut protocol) = wire;
    let name = auth.name();
    let (mut backend, mut bots_target) = backend_target;
    let commands = CommandHandler::new(pm.clone());
    loop {
        let follow_controller = crate::bots::follow::Controller::default();
        let mut map_viewer = crate::bots::manual_map::Viewer::default();
        tracing::info!("backend: requesting client reconfiguration");
        send(&mut writer, &packet(0x74), -1).await?;
        timeout(Duration::from_secs(15), async {
            loop {
                if id(&read_packet(&mut reader, -1).await?)? == 0x0f {
                    return Ok::<_, anyhow::Error>(());
                }
            }
        })
        .await??;
        tracing::info!("backend: client acknowledged reconfiguration");
        if !crate::translation::skips_configuration(protocol) {
            send(&mut backend, &packet(3), compression).await?;
        }
        let peer = backend.peer_addr().ok();
        let notice =
            |kicked, reason: &str| ui::disconnect_notice(&bots_target, peer, kicked, reason);
        let (mut br, mut bw) = backend.into_split();
        let mut client_read = Box::pin(read_packet(&mut reader, -1));
        let mut backend_read = Box::pin(read_packet(&mut br, compression));
        let mut translator = crate::translation::Backend::for_protocol(protocol)?;
        let mut pending: Vec<BytesMut> = Vec::new();
        let mut replayed = forward_profile(
            &mut bw,
            &mut writer,
            compression,
            &mut translator,
            client_profile,
        )
        .await?;
        let mut play = false;
        let mut backend_play = false;
        let mut loading_deadline = Some(tokio::time::Instant::now() + Duration::from_secs(45));
        let mut watchdog = tokio::time::interval(Duration::from_secs(1));

        let mut registries = ClientRegistries::new();
        let mut keepalive: Option<(i64, std::time::Instant)> = None;
        let mut ping_ms = 0;
        let mut chunks = 0u64;
        let mut moves = 0u64;
        let mut tab_tick = tokio::time::interval(Duration::from_millis(250));
        let mut actionbar_tick = tokio::time::interval(Duration::from_secs(1));
        let mut tps = hud::Tps::default();
        let mut map_tick = tokio::time::interval(Duration::from_millis(100));
        let mut backend_tab: Option<BytesMut> = None;
        let mut tab_counts = None;
        let mut tab_ready = false;
        const LAG_AFTER: Duration = Duration::from_secs(3);
        let mut last_backend = std::time::Instant::now();
        let mut lag_shown = false;
        let mut registry_frames = Vec::new();
        let mut registry_bytes = 0usize;
        let next = 'relay: loop {
            tokio::select! {
                p=&mut client_read=>{
                    let p=p?; drop(client_read); client_read=Box::pin(read_packet(&mut reader,-1));
                    let pid=id(&p)?;
                    if let Some(kind)=client_profile.observe(&p,play)? {
                        if !play && replayed.remove(&kind).is_some_and(|old| old.as_ref()==p.as_ref()) {continue;}
                    }
                    if play && backend_play && (pid==0x2b || (matches!(pid,0x1d..=0x20) && chunks>0)) {loading_deadline=None;}
                    if play {let _=follow_controller.observe(&p,false);}
                    if play && matches!(pid,0x1d..=0x20) {
                        moves+=1;
                        if moves==1 {tracing::info!("backend: first client movement forwarded");}
                    }
                    if play && pid==0 {tracing::info!("backend: teleport confirmation forwarded");}
                    if play && pid == 0x1b {
                        let mut c=Cursor::new(p.as_ref()); read_varint(&mut c)?;
                        if c.remaining()==8 {let reply=c.get_i64(); if let Some((id,start))=keepalive {if id==reply {ping_ms=start.elapsed().as_millis();keepalive=None;}}}
                    }
                    let mut custom_command=None;
                    if play && pid == 8 {
                        let mut c=Cursor::new(p.as_ref());read_varint(&mut c)?;
                        let message=read_string(&mut c,1024)?;
                        custom_command=auth.chat_command(&message).map(str::to_owned);
                        if custom_command.is_none() {
                            if manual_map_command(&mut map_viewer,&message,&auth.owner,&bots_target,&mut writer).await? {continue;}
                            if crate::bots::formation::is_menu(&message) {
                                let reply=crate::bots::formation::dialog();
                                send(&mut writer,&reply,-1).await?;continue;
                            }
                            if let Some(answer)=follow_controller.command(&message,&bots_target,&auth.owner).or_else(||crate::bots::handle_chat(&message,Some((&bots_target,protocol)),&auth.owner,&auth.accounts)) {
                                for p in map_viewer.after_command(&message,&answer) {send(&mut writer,&p,-1).await?;}
                                send(&mut writer,&ui::chat(&answer),-1).await?;continue;
                            }
                        }
                    }
                    if play && (pid==6 || pid==7 || custom_command.is_some()) {
                        let cmd=if let Some(cmd)=custom_command {
                            cmd
                        } else {
                            let mut c=Cursor::new(p.as_ref());read_varint(&mut c)?;read_string(&mut c,32767)?
                        };
                        if manual_map_command(&mut map_viewer,&cmd,&auth.owner,&bots_target,&mut writer).await? {continue;}
                        if crate::bots::formation::is_menu(&cmd) {
                            let reply=crate::bots::formation::dialog();
                            send(&mut writer,&reply,-1).await?;continue;
                        }
                        if cmd.trim()=="lobby" && (pid==8 || auth.command_prefix()=="/") {
                            tracing::info!(server=%bots_target, "player returned to lobby");
                            break Err(ui::chat("§7Ты в лобби OmarProxy. Обратно: /connect"));
                        }
                        if cmd.split_whitespace().next()==Some("help") {send(&mut writer,&crate::commands::help(auth,true,&cmd),-1).await?;continue;}
                        if let Some(answer)=auth.account_command(&cmd) {send(&mut writer,&ui::chat(&answer),-1).await?;continue;}
                        if let Some(reply)=crate::ui::menu::handle(&cmd,name) {send(&mut writer,&reply,-1).await?;continue;}
                        if let Some(reply)=crate::bots::settings::handle(&cmd,&auth.owner) {send(&mut writer,&reply,-1).await?;continue;}
                        if let Some(answer)=follow_controller.command(&cmd,&bots_target,&auth.owner).or_else(||crate::bots::handle_chat(&cmd,Some((&bots_target,protocol)),&auth.owner,&auth.accounts)) {
                            for p in map_viewer.after_command(&cmd,&answer) {send(&mut writer,&p,-1).await?;}
                            send(&mut writer,&ui::chat(&answer),-1).await?;continue;
                        }
                        if let Some(reply)=crate::version_dialog::handle(&cmd, &auth.owner) {
                            send(&mut writer,&reply,-1).await?;continue;
                        }
                        if cmd.split_whitespace().next()==Some("connect") {
                            let opened=match connect::command(&cmd,name) {
                                Ok(target)=>connect::open(&target).await.map(|opened| (opened, format!("{}:{}", target.0, target.1))),
                                Err(e)=>Err(e),
                            };
                            match opened {Ok(next)=>break Ok(next),Err(e)=>send(&mut writer,&ui::error(&crate::ui::errors::describe(&e)),-1).await?,}
                            continue;
                        }
                        let answer=if cmd.trim()=="ping" {Some(format!("§7Пинг до OmarProxy: {ping_ms} мс"))} else {commands.handle_command(&cmd).await};
                        if let Some(answer)=answer {send(&mut writer,&ui::chat(&answer),-1).await?;continue;}
                        if pid==8 {
                            send(&mut writer,&ui::chat(&format!("§7Неизвестная команда. §b{}help",auth.command_prefix())),-1).await?;
                            continue;
                        }
                    }
                    if play && pid==17 {
                        let mut c=Cursor::new(p.as_ref());
                        read_varint(&mut c)?;
                        crate::bots::mirror_click(&p[c.position() as usize..],&bots_target,&auth.owner);
                    }
                    if let Some(t)=&mut translator {
                        let output=t.translate(&p,false)?;
                        for packet in output.server {send(&mut bw,&packet,compression).await?;}
                        for packet in output.client {
                            if !play {observe_registry(&mut registries,&packet);}
                            send(&mut writer,&packet,-1).await?;
                        }
                        pending.extend(output.deferred);
                    }else{send(&mut bw,&p,compression).await?;}
                    if !play && pid==3 {play=true;tracing::info!("backend: configuration complete, entering play");}
                    else if play && pid==0x0f {
                        play=false;registries.clear();backend_tab=None;tab_counts=None;tab_ready=false;
                        map_viewer=Default::default();
                        replayed=forward_profile(&mut bw,&mut writer,compression,&mut translator,client_profile).await?;
                    }
                }
                read=async { if pending.is_empty() {Some((&mut backend_read).await)} else {None} }=>{
                    let packets=match read {
                    None=>std::mem::take(&mut pending),
                    Some(p)=>{
                    let p=match p {
                        Ok(p)=>p,
                        Err(e)=>{
                            tracing::info!(server=%bots_target, error=%e, "backend connection closed");
                            break Err(notice(false, &crate::ui::errors::describe(&e)));
                        }
                    };drop(backend_read);backend_read=Box::pin(read_packet(&mut br,compression));
                    last_backend=std::time::Instant::now();
                    if std::mem::take(&mut lag_shown) {send(&mut writer,&hud::title::clear(),-1).await?;}
                    if let Some(t)=&mut translator {
                        let output=t.translate(&p,true)?;
                        for packet in output.server {send(&mut bw,&packet,compression).await?;}
                        output.client
                    }else{vec![p]}
                    }
                    };
                    for p in packets {
                    let pid=id(&p)?;
                    if play && map_viewer.observe_backend(&p) {continue;}
                    if play {let _=follow_controller.observe(&p,true);}
                    if !backend_play {observe_registry(&mut registries,&p);}
                    let disconnect=(backend_play && pid==0x20) || (!backend_play && pid==2);
                    if play && pid==0x2c {chunks+=1;if chunks==1 {tracing::info!("backend: first chunk forwarded");}}
                    if play && pid==hud::UPDATE_TIME {let mut c=Cursor::new(p.as_ref());if read_varint(&mut c).is_ok() && c.remaining()>=8 {tps.observe(c.get_i64(),std::time::Instant::now());}}
                    if play && pid==0x46 {tracing::info!("backend: teleport forwarded; chunks={chunks}, movement_packets={moves}");}
                    if disconnect {
                        let reason = disconnect_reason(&p);
                        tracing::info!(server=%bots_target, %reason, "backend kicked player");
                        break 'relay Err(notice(true, crate::ui::errors::minecraft_reason(&reason).unwrap_or(&reason)));
                    }
                    if !backend_play && matches!(pid, command_tree::REGISTRY_DATA_ID | 0x0d) {
                        registry_bytes += p.len();
                        ensure!(registry_bytes <= 64 * 1024 * 1024 && registry_frames.len() < 8192, "Backend registries too large");
                        registry_frames.push(p);
                        continue;
                    }
                    if !backend_play && pid == 3 {
                        for frame in registry_frames.drain(..) {
                            send(&mut writer, &frame, -1).await?;
                        }
                        registry_bytes = 0;
                    }
                    if play && backend_play && matches!(pid, 0x77 | 0x3f | 0x21) {
                        if let Some(line)=client_chat_line(&p) {
                            crate::bots::chat_feed::player_saw(&auth.owner,&line,&crate::bots::bot_names(&auth.owner));
                        }
                    }
                    if play && pid==0x2b {
                        let mut c=Cursor::new(p.as_ref());read_varint(&mut c)?;
                        if c.remaining()==8 {keepalive=Some((c.get_i64(), std::time::Instant::now()));}
                    }
                    if play && pid==0x10 {
                        send(&mut writer,&client_commands(&p,protocol,&registries)?,-1).await?;
                    } else if play && pid==0x44 {
                        let highlighted=crate::bots::tab::highlight(&p).unwrap_or_else(|_|p.clone());
                        send(&mut writer,&highlighted,-1).await?;
                    } else if play && pid==0x78 {
                        let counts=auth.tab_bots();
                        send(&mut writer,&wrap_tab(&p,&bots_target,counts)?,-1).await?;
                        backend_tab=Some(p);tab_counts=Some(counts);tab_ready=true;
                    } else {
                        send(&mut writer,&p,-1).await?;
                        if play && pid==0x30 {
                            let counts=auth.tab_bots();
                            send(&mut writer,&hud::tab(Some(&bots_target),Some(counts)),-1).await?;
                            tab_counts=Some(counts);tab_ready=true;
                        }
                    }
                    if !backend_play && pid==3 {backend_play=true;}
                    else if backend_play && pid==0x74 {
                        backend_play=false;loading_deadline=Some(tokio::time::Instant::now()+Duration::from_secs(45));
                        tab_ready=false;
                    }
                    }
                }
                _=map_tick.tick(), if play => {
                    if backend_play && tab_ready {
                        for line in crate::bots::take_notices(&auth.owner) {
                            send(&mut writer, &ui::chat(&line), -1).await?;
                        }
                        for p in crate::bots::chat_feed::take(&auth.owner) {
                            send(&mut writer, &p, -1).await?;
                        }
                    }
                    if let Some(reply)=map_viewer.auto_reply(&auth.owner,&bots_target)? {
                        for p in reply.packets {send(&mut writer,&p,-1).await?;}
                        send(&mut writer,&ui::chat(&reply.message),-1).await?;
                    }
                }
                _=watchdog.tick()=> {
                    let silent=last_backend.elapsed();
                    if play && backend_play && silent>=LAG_AFTER {
                        for p in hud::title::lag(silent.as_secs()) {send(&mut writer,&p,-1).await?;}
                        lag_shown=true;
                    }
                    if loading_deadline.is_some_and(|deadline| tokio::time::Instant::now()>=deadline) {
                        let reason=if play {"Сервер не завершил загрузку мира за 45 секунд."} else {"Сервер не завершил настройку подключения за 45 секунд."};
                        tracing::warn!(server=%bots_target,play,chunks,moves,"backend: loading timeout");
                        break Err(notice(false, reason));
                    }
                }
                _=actionbar_tick.tick(), if play && backend_play => {
                    let grounded=crate::bots::grounded_on(&auth.owner,&bots_target);
                    send(&mut writer,&hud::actionbar_packet(auth.tab_bots(),grounded,tps.value(),ping_ms),-1).await?;
                }
                _=tab_tick.tick(), if play && tab_ready => {
                    let counts=auth.tab_bots();
                    if tab_counts != Some(counts) {
                        let packet=if let Some(original)=&backend_tab {wrap_tab(original,&bots_target,counts)?}
                            else {hud::tab(Some(&bots_target),Some(counts))};
                        send(&mut writer,&packet,-1).await?;
                        tab_counts=Some(counts);
                    }
                }
            }
        };
        drop(backend_read);
        drop(br);
        drop(bw);
        match next {
            Ok((opened, target)) => {
                drop(client_read);
                (backend, compression, protocol) = opened;
                bots_target = target;
            }
            Err(message) => {
                let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
                if backend_play {
                    send(&mut writer, &packet(0x74), -1).await?;
                }
                if play || backend_play {
                    loop {
                        let frame = tokio::time::timeout_at(deadline, client_read).await??;
                        client_read = Box::pin(read_packet(&mut reader, -1));
                        if id(&frame)? == 0x0f {
                            break;
                        }
                    }
                }
                super::proxy::send_lobby_configuration(&mut writer).await?;
                loop {
                    let frame = tokio::time::timeout_at(deadline, client_read).await??;
                    if id(&frame)? == 3 {
                        break;
                    }
                    client_profile.observe(&frame, false)?;
                    client_read = Box::pin(read_packet(&mut reader, -1));
                }
                return Ok((reader.reunite(writer)?, message));
            }
        }
    }
}

async fn manual_map_command(
    viewer: &mut crate::bots::manual_map::Viewer,
    command: &str,
    owner: &str,
    server: &str,
    writer: &mut OwnedWriteHalf,
) -> Result<bool> {
    let Some(result) = viewer.command(command, owner, server) else {
        return Ok(false);
    };
    match result {
        Ok(reply) => {
            for p in reply.packets {
                send(writer, &p, -1).await?;
            }
            send(writer, &ui::chat(&reply.message), -1).await?;
        }
        Err(e) => send(writer, &ui::error(&crate::ui::errors::describe(&e)), -1).await?,
    }
    Ok(true)
}

async fn forward_profile(
    backend: &mut OwnedWriteHalf,
    client: &mut OwnedWriteHalf,
    compression: i32,
    translator: &mut Option<crate::translation::Backend>,
    profile: &ClientProfile,
) -> Result<std::collections::HashMap<Kind, BytesMut>> {
    let mut sent = std::collections::HashMap::new();
    for (kind, frame) in profile.configuration() {
        if let Some(translator) = translator {
            let output = translator.translate(&frame, false)?;
            for frame in output.server {
                send(backend, &frame, compression).await?;
            }
            for frame in output.client {
                send(client, &frame, -1).await?;
            }
        } else {
            send(backend, &frame, compression).await?;
        }
        sent.insert(kind, frame);
    }
    tracing::info!(
        packets = sent.len(),
        "backend: preserved client profile forwarded"
    );
    Ok(sent)
}

fn client_chat_line(p: &[u8]) -> Option<String> {
    let mut c = Cursor::new(p);
    let pid = read_varint(&mut c).ok()?;
    let rest = &p[c.position() as usize..];
    match pid {
        0x77 => {
            let tag = nbt::read(&mut c).ok()??;
            (c.remaining() == 1 && c.get_u8() == 0).then(|| crate::protocol::plain(&tag))
        }
        0x3f => crate::bots::incoming_chat(rest, true),
        0x21 => crate::bots::incoming_chat(rest, false),
        _ => None,
    }
}

fn observe_registry(registries: &mut ClientRegistries, p: &[u8]) {
    if id(p).ok() == Some(command_tree::REGISTRY_DATA_ID) {
        if let Err(e) = registries.observe(p) {
            tracing::debug!("Ignoring malformed registry_data: {e:#}");
        }
    }
}

fn client_commands(
    p: &[u8],
    backend_protocol: i32,
    registries: &ClientRegistries,
) -> Result<BytesMut> {
    if registries.synced_len() == 0 {
        tracing::warn!(
            "No registry_data observed; synced-registry arguments will be treated as missing"
        );
    }
    match command_tree::client_tree(p, registries) {
        Ok((out, report)) => {
            command_tree::log_report(&report, backend_protocol);
            Ok(out)
        }
        Err(e) => {
            let fallback = if backend_protocol != crate::versions::CLIENT_PROTOCOL {
                Err(anyhow::anyhow!("no legacy merge for translated trees"))
            } else {
                merge_commands(p)
            };
            match fallback {
                Ok(out) => {
                    tracing::warn!(
                        backend_protocol,
                        "Command tree conversion failed, legacy merge used: {e:#}"
                    );
                    Ok(out)
                }
                Err(_) => {
                    tracing::warn!(
                        backend_protocol,
                        "Command tree conversion failed, proxy command tree used: {e:#}"
                    );
                    Ok(crate::world::commands())
                }
            }
        }
    }
}

fn merge_commands(p: &[u8]) -> Result<BytesMut> {
    let mut c = Cursor::new(p);
    read_varint(&mut c)?;
    let count = read_varint(&mut c)?;
    ensure!(count > 0 && count < 100_000, "Invalid command count");
    let root_start = c.position() as usize;

    if p.get(root_start) != Some(&0) || p.last() != Some(&0) {
        return Ok(BytesMut::from(p));
    }
    c.set_position((root_start + 1) as u64);
    let children = read_varint(&mut c)?;
    ensure!(children >= 0 && children <= count, "Invalid root children");
    let start = c.position() as usize;
    for _ in 0..children {
        read_varint(&mut c)?;
    }
    let end = c.position() as usize;
    let mut b = packet(0x10);
    write_varint(&mut b, count + 7);
    b.put_u8(0);
    write_varint(&mut b, children + 5);
    b.extend_from_slice(&p[start..end]);
    for i in [0, 1, 2, 3, 5] {
        write_varint(&mut b, count + i);
    }
    b.extend_from_slice(&p[end..p.len() - 1]);
    for name in ["omar", "online", "ping"] {
        b.put_u8(5);
        write_varint(&mut b, 0);
        write_string(&mut b, name);
    }
    b.put_u8(1);
    write_varint(&mut b, 1);
    write_varint(&mut b, count + 4);
    write_string(&mut b, "connect");
    b.put_u8(6);
    write_varint(&mut b, 0);
    write_string(&mut b, "address");
    write_varint(&mut b, 5);
    write_varint(&mut b, 2);
    b.put_u8(5);
    write_varint(&mut b, 1);
    write_varint(&mut b, count + 6);
    write_string(&mut b, "version");
    b.put_u8(6);
    write_varint(&mut b, 0);
    write_string(&mut b, "target");
    write_varint(&mut b, 5);
    write_varint(&mut b, 0);
    write_varint(&mut b, 0);
    Ok(b)
}

fn skip_tag(data: &[u8], pos: &mut usize, tag: u8, depth: usize) -> Result<()> {
    ensure!(depth < 64, "NBT nesting limit");
    fn take<'a>(d: &'a [u8], p: &mut usize, n: usize) -> Result<&'a [u8]> {
        ensure!(n <= d.len().saturating_sub(*p), "Truncated NBT");
        let s = &d[*p..*p + n];
        *p += n;
        Ok(s)
    }
    fn len(d: &[u8], p: &mut usize) -> Result<usize> {
        let n = i32::from_be_bytes(take(d, p, 4)?.try_into()?);
        ensure!((0..=2097151).contains(&n), "NBT length");
        Ok(n as usize)
    }
    match tag {
        1 => {
            take(data, pos, 1)?;
        }
        2 => {
            take(data, pos, 2)?;
        }
        3 | 5 => {
            take(data, pos, 4)?;
        }
        4 | 6 => {
            take(data, pos, 8)?;
        }
        8 => {
            let n = u16::from_be_bytes(take(data, pos, 2)?.try_into()?) as usize;
            take(data, pos, n)?;
        }
        7 | 11 | 12 => {
            let n = len(data, pos)?;
            let width = match tag {
                11 => 4,
                12 => 8,
                _ => 1,
            };
            take(data, pos, n * width)?;
        }
        9 => {
            let t = take(data, pos, 1)?[0];
            let n = len(data, pos)?;
            for _ in 0..n {
                skip_tag(data, pos, t, depth + 1)?;
            }
        }
        10 => loop {
            let t = take(data, pos, 1)?[0];
            if t == 0 {
                break;
            }
            let n = u16::from_be_bytes(take(data, pos, 2)?.try_into()?) as usize;
            take(data, pos, n)?;
            skip_tag(data, pos, t, depth + 1)?;
        },
        _ => anyhow::bail!("Unknown NBT type"),
    }
    Ok(())
}
fn wrap_tab(p: &[u8], server: &str, bots: crate::bots::Quota) -> Result<BytesMut> {
    let mut c = Cursor::new(p);
    read_varint(&mut c)?;
    let start = c.position() as usize;
    ensure!(start < p.len(), "Missing header");
    let tag = p[start];
    let mut end = start + 1;
    skip_tag(p, &mut end, tag, 0)?;
    let mut b = packet(0x78);

    let header = nbt::read(&mut Cursor::new(&p[start..end]))?
        .ok_or_else(|| anyhow::anyhow!("Missing header component"))?;
    use crate::ui::theme;
    let header = if header.kind() == 10 {
        header
    } else {
        let kind = header.kind();
        theme::compound(vec![
            ("text", theme::s("")),
            ("extra", nbt::Tag::List(kind, vec![header])),
        ])
    };
    nbt::write(
        &mut b,
        &theme::join(vec![
            hud::tab_header(Some(server), Some(bots)),
            theme::text("\n", theme::TEXT),
            header,
        ]),
    );
    b.extend_from_slice(&p[end..]);
    Ok(b)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disconnect_reason_keeps_visible_text() {
        let mut frame = packet(2);
        nbt::write(
            &mut frame,
            &crate::ui::theme::join(vec![
                crate::ui::theme::text("Connection rejected: ", "red"),
                crate::ui::theme::text("read the server message", "white"),
            ]),
        );
        assert_eq!(
            disconnect_reason(&frame),
            "Connection rejected: read the server message"
        );
        assert_eq!(disconnect_reason(&[2]), "Сервер закрыл соединение");
    }
    #[test]
    fn tab_preserves_footer() {
        let mut b = packet(0x78);
        text(&mut b, "Server");
        text(&mut b, "Footer");
        let out = wrap_tab(
            &b,
            "135.125.188.210:20051",
            crate::bots::Quota {
                online: 12,
                limit: 1500,
            },
        )
        .unwrap();
        assert!(out.windows(6).any(|s| s == b"Server"));
        assert!(out.ends_with(b"Footer"));
        assert!(out.windows(21).any(|s| s == b"135.125.188.210:20051"));
        assert!(out
            .windows("Боты: ".len())
            .any(|s| s == "Боты: ".as_bytes()));
        assert!(out.windows(2).any(|s| s == b"12"));
        assert!(out.windows(6).any(|s| s == b"/ 1500"));
    }
}

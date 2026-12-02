use crate::ui::hud;
use crate::{
    commands::CommandHandler, packet_handler as ui, player::PlayerManager, protocol::*, world,
};
use anyhow::{ensure, Result};
use bytes::{Buf, BufMut};
use std::{io::Cursor, sync::Arc, time::Duration};
use tokio::{
    net::TcpStream,
    sync::RwLock,
    time::{timeout, Instant},
};

async fn receive(client: &mut TcpStream) -> Result<bytes::BytesMut> {
    timeout(Duration::from_secs(15), read_packet(client, -1)).await?
}
async fn disconnect(client: &mut TcpStream, message: &str) -> Result<()> {
    let mut b = packet(0);
    write_string(&mut b, &ui::kick_json(message));
    send(client, &b, -1).await
}
pub async fn serve(
    mut client: TcpStream,
    pm: Arc<RwLock<PlayerManager>>,
    accounts: Arc<crate::accounts::Accounts>,
) -> Result<()> {
    let peer_ip = client.peer_addr()?.ip();
    client.set_nodelay(true)?;
    let handshake = receive(&mut client).await?;
    let mut c = Cursor::new(handshake.as_ref());
    ensure!(read_varint(&mut c)? == 0, "Expected handshake");
    let version = read_varint(&mut c)?;
    read_string(&mut c, 1024)?;
    ensure!(c.remaining() >= 2, "Missing port");
    c.advance(2);
    let state = read_varint(&mut c)?;
    if state == 1 {
        let request = receive(&mut client).await?;
        ensure!(id(&request)? == 0, "Expected status request");
        let mut b = packet(0);
        write_string(
            &mut b,
            &serde_json::json!({
                "version":{"name":"OmarProxy 1.21.11","protocol":774},
                "players":{"max":100,"online":pm.read().await.count()},
                "description":ui::motd(),
                "enforcesSecureChat":false
            })
            .to_string(),
        );
        send(&mut client, &b, -1).await?;
        let ping = receive(&mut client).await?;
        ensure!(id(&ping)? == 1 && ping.len() == 9, "Invalid ping");
        return send(&mut client, &ping, -1).await;
    }
    ensure!(state == 2, "Unsupported intention");
    if version != 774 {
        return disconnect(&mut client, "Нужен Minecraft Java 1.21.11").await;
    }
    let login = receive(&mut client).await?;
    let mut c = Cursor::new(login.as_ref());
    ensure!(read_varint(&mut c)? == 0, "Expected login start");
    let name = read_string(&mut c, 16)?;
    ensure!(
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        "Invalid username"
    );
    ensure!(c.remaining() == 16, "Expected login UUID");

    let mut hash = md5::compute(format!("OfflinePlayer:{name}")).0;
    hash[6] = (hash[6] & 15) | 0x30;
    hash[8] = (hash[8] & 63) | 0x80;
    let uuid = uuid::Uuid::from_bytes(hash);
    let mut success = packet(2);
    success.extend_from_slice(uuid.as_bytes());
    write_string(&mut success, &name);
    write_varint(&mut success, 0);
    send(&mut client, &success, -1).await?;
    ensure!(
        id(&receive(&mut client).await?)? == 3,
        "Expected login acknowledgement"
    );
    send_lobby_configuration(&mut client).await?;
    let mut client_profile = super::client_profile::ClientProfile::default();
    timeout(Duration::from_secs(20), async {
        loop {
            let frame = read_packet(&mut client, -1).await?;
            if id(&frame)? == 3 {
                return Ok::<_, anyhow::Error>(());
            }
            client_profile.observe(&frame, false)?;
        }
    })
    .await??;

    let session = uuid::Uuid::new_v4();
    let auth = crate::accounts::Session::new(accounts, &name, peer_ip);
    let result = play(
        client,
        pm.clone(),
        uuid,
        &name,
        auth,
        session,
        client_profile,
    )
    .await;
    pm.write().await.remove_player(&session);
    result
}
pub(super) async fn send_lobby_configuration(
    client: &mut (impl tokio::io::AsyncWrite + Unpin),
) -> Result<()> {
    let mut flags = packet(0x0c);
    write_varint(&mut flags, 1);
    write_string(&mut flags, "minecraft:vanilla");
    send(&mut *client, &flags, -1).await?;

    let mut registries = &include_bytes!("../../assets/registries-1.21.11.bin")[..];
    while !registries.is_empty() {
        let mut c = Cursor::new(registries);
        let len = read_varint(&mut c)? as usize;
        let start = c.position() as usize;
        send(&mut *client, &registries[start..start + len], -1).await?;
        registries = &registries[start + len..];
    }

    send(
        &mut *client,
        include_bytes!("../../assets/tags-1.21.11.bin"),
        -1,
    )
    .await?;
    send(&mut *client, &packet(3), -1).await?;
    Ok(())
}

async fn play(
    mut client: TcpStream,
    pm: Arc<RwLock<PlayerManager>>,
    uuid: uuid::Uuid,
    name: &str,
    mut auth: crate::accounts::Session,
    session: uuid::Uuid,
    mut client_profile: super::client_profile::ClientProfile,
) -> Result<()> {
    if auth.authenticated {
        pm.write().await.add_player(session, name.to_owned());
        crate::bots::warm_proxies();
    }
    let mut return_notice = None::<bytes::BytesMut>;
    let mut first_visit = true;
    'lobby: loop {
        for b in world::initial(uuid, name) {
            if id(&b)? == 0x10 && !auth.authenticated {
                send(&mut client, &world::auth_commands(), -1).await?;
            } else {
                send(&mut client, &b, -1).await?;
            }
        }
        let count = pm.read().await.count();
        let mut sidebar_state = (count, auth.sidebar());
        let mut tab_state = auth.authenticated.then(|| auth.tab_bots());
        send(&mut client, &hud::tab(None, tab_state), -1).await?;
        for b in hud::scoreboard(name, count, true, auth.sidebar()) {
            send(&mut client, &b, -1).await?;
        }
        if std::mem::take(&mut first_visit) {
            use crate::ui::theme;
            let subtitle = if auth.authenticated {
                theme::join(vec![
                    theme::text("С возвращением, ", theme::MUTED),
                    theme::text(name, theme::TEXT),
                ])
            } else {
                theme::join(theme::legacy(&auth.prompt_command()))
            };
            for b in hud::welcome(subtitle) {
                send(&mut client, &b, -1).await?;
            }
        }
        if let Some(message) = return_notice.take() {
            send(&mut client, &message, -1).await?;
        } else if auth.authenticated {
            send(&mut client, &ui::chat("§aВход по сохранённой сессии."), -1).await?;
        } else {
            send(&mut client, &ui::chat(&auth.prompt()), -1).await?;
        }
        let commands = CommandHandler::new(pm.clone());
        let (mut reader, mut writer) = client.into_split();
        let mut tick = tokio::time::interval_at(
            Instant::now() + Duration::from_secs(5),
            Duration::from_secs(5),
        );
        let mut next_auth_hint = Instant::now() + Duration::from_secs(30);
        let mut pending: Option<(i64, Instant)> = None;
        let mut keep_id = 0i64;
        let mut ping = 0u128;
        let mut teleport = 1;
        let mut awaiting_teleport = Some(1);
        let mut physics = crate::physics::Physics::new();
        let mut roster_tick = tokio::time::interval(Duration::from_millis(250));
        let mut known_players = std::collections::HashMap::from([(uuid, name.to_owned())]);

        let mut read = Box::pin(read_packet(&mut reader, -1));
        loop {
            tokio::select! {
                result=&mut read=> {
                    let p=result?;
                    drop(read);
                    read=Box::pin(read_packet(&mut reader,-1));
                    let mut c=Cursor::new(p.as_ref()); let pid=read_varint(&mut c)?;
                    client_profile.observe(&p,true)?;
                    match pid {
                        0 => {
                            let confirmed=read_varint(&mut c)?;
                            if awaiting_teleport==Some(confirmed) {awaiting_teleport=None;}
                        }
                        0x1b=> {
                            ensure!(c.remaining()==8,"Invalid keepalive"); let reply=c.get_i64();
                            if let Some((expected,start))=pending {
                                ensure!(reply==expected,"Unexpected keepalive"); ping=start.elapsed().as_millis(); pending=None;
                            }
                        }
                        6|7|8=> {
                            let input=read_string(&mut c,if pid==8 {1024} else {32767})?;
                            let cmd=if pid==8 {
                                if let Some(command)=auth.chat_command(&input) {
                                    command.to_owned()
                                } else {
                                    if !auth.authenticated {send(&mut writer,&ui::chat(&auth.prompt()),-1).await?;continue;}
                                    if let Some(answer)=crate::bots::handle_chat(&input,None,&auth.owner,&auth.accounts) {
                                        send(&mut writer,&ui::chat(&answer),-1).await?;continue;
                                    }

                                    send(&mut writer,&ui::chat_line(name,&input),-1).await?;
                                    continue;
                                }
                            } else {
                                input
                            };
                            if cmd.split_whitespace().next() == Some("help") {
                                send(&mut writer,&crate::commands::help(&auth,false,&cmd),-1).await?;continue;
                            }
                            if !auth.authenticated {
                                let answer = auth.authenticate_command(&cmd).await;
                                if auth.authenticated {
                                    pm.write().await.add_player(session, name.to_owned());
                                    crate::bots::warm_proxies();
                                    send(&mut writer,&world::commands(),-1).await?;
                                    let count=pm.read().await.count();
                                    sidebar_state=(count,auth.sidebar());
                                    tab_state=Some(auth.tab_bots());
                                    send(&mut writer,&hud::tab(None,tab_state),-1).await?;
                                    for b in hud::scoreboard(name,count,false,auth.sidebar()) {send(&mut writer,&b,-1).await?;}
                                }
                                send(&mut writer,&ui::chat(&answer),-1).await?;
                                continue;
                            }
                            if matches!(cmd.split_whitespace().next(), Some("login"|"l"|"register"|"reg")) {
                                send(&mut writer,&ui::chat("§7Ты уже вошёл в аккаунт."),-1).await?;continue;
                            }
                            if let Some(answer)=auth.account_command(&cmd) {send(&mut writer,&ui::chat(&answer),-1).await?;continue;}
                            if let Some(reply)=crate::ui::menu::handle(&cmd,name) {send(&mut writer,&reply,-1).await?;continue;}
                            if let Some(reply)=crate::bots::settings::handle(&cmd,&auth.owner) {send(&mut writer,&reply,-1).await?;continue;}
                            if let Some(answer)=crate::bots::handle_chat(&cmd,None,&auth.owner,&auth.accounts) {
                                send(&mut writer,&ui::chat(&answer),-1).await?;continue;
                            }
                            if let Some(reply)=crate::version_dialog::handle(&cmd, &auth.owner) {
                                send(&mut writer,&reply,-1).await?;continue;
                            }
                            if cmd.split_whitespace().next() == Some("connect") {
                                let opened = match crate::connect::command(&cmd, name) {
                                    Ok(target) => crate::connect::open(&target).await.map(|opened| (opened, format!("{}:{}", target.0, target.1))),
                                    Err(e) => Err(e),
                                };
                                match opened {
                                    Ok(((backend, compression, protocol), bots_target)) => {
                                        drop(read);
                                        let mut remove = packet(0x43);
                                        write_varint(&mut remove, known_players.len() as i32);
                                        for id in known_players.keys() { remove.extend_from_slice(id.as_bytes()); }
                                        send(&mut writer, &remove, -1).await?;
                                        let (socket, message) = crate::backend::relay(reader, writer, (backend, bots_target), (compression, protocol), pm.clone(), &auth, &mut client_profile).await?;
                                        client = socket;
                                        return_notice = Some(message);
                                        continue 'lobby;
                                    }
                                    Err(e) => send(&mut writer, &ui::error(&crate::ui::errors::describe(&e)), -1).await?,
                                }
                                continue;
                            }
                            let answer=match cmd.split_whitespace().next() {
                                Some("spawn")=> { physics=crate::physics::Physics::new(); teleport+=1; awaiting_teleport=Some(teleport); send(&mut writer,&world::position(teleport),-1).await?; Some("§7Ты на спавне.".into()) }
                                Some("ping")=>Some(format!("§7Пинг: {ping} мс")),
                                Some("lobby")=>Some("§7Ты уже в лобби.".into()),
                                _=>commands.handle_command(&cmd).await,
                            }.unwrap_or_else(||format!("§7Неизвестная команда. §b{}help",auth.command_prefix()));
                            send(&mut writer,&ui::chat(&answer),-1).await?;
                        }
                        0x1d|0x1e=> {
                            if !auth.authenticated {
                                if awaiting_teleport.is_none() {
                                    teleport+=1; awaiting_teleport=Some(teleport);
                                    send(&mut writer,&world::position(teleport),-1).await?;
                                }
                                continue;
                            }

                            ensure!(c.remaining()>=24,"Truncated movement");
                            let x=c.get_f64(); let y=c.get_f64(); let z=c.get_f64();
                            if awaiting_teleport.is_none() {
                                if let Some(at)=physics.move_to([x,y,z]) {
                                    teleport+=1; awaiting_teleport=Some(teleport);
                                    send(&mut writer,&world::position_at(teleport,at),-1).await?;
                                }
                            }
                        }
                        _=>{}
                    }
                }
                _=roster_tick.tick()=> {
                    if auth.authenticated {
                        for line in crate::bots::take_notices(&auth.owner) {
                            send(&mut writer, &ui::chat(&line), -1).await?;
                        }
                        for p in crate::bots::chat_feed::take(&auth.owner) {
                            send(&mut writer, &p, -1).await?;
                        }
                    }
                    let count=pm.read().await.count();
                    let state=(count,auth.sidebar());
                    if state != sidebar_state {
                        for b in hud::scoreboard(name,count,false,state.1) {send(&mut writer,&b,-1).await?;}
                        sidebar_state=state;
                    }
                    let tab=auth.authenticated.then(||auth.tab_bots());
                    if tab != tab_state {
                        send(&mut writer,&hud::tab(None,tab),-1).await?;
                        tab_state=tab;
                    }
                    let current = pm.read().await.roster();
                    for (id, player_name) in &current {
                        if !known_players.contains_key(id) {
                            send(&mut writer, &world::player_info(*id, player_name), -1).await?;
                        }
                    }
                    let removed: Vec<_> = known_players.keys().filter(|id| !current.contains_key(id)).collect();
                    if !removed.is_empty() {
                        let mut b = packet(0x43);
                        write_varint(&mut b, removed.len() as i32);
                        for id in removed { b.extend_from_slice(id.as_bytes()); }
                        send(&mut writer, &b, -1).await?;
                    }
                    known_players = current;
                }
                _=tick.tick()=> {
                    if auth.expired() {
                        send(&mut writer,&ui::kick("Время входа истекло.\nПодключись снова и введи /login или /register."),-1).await?;return Ok(());
                    }
                    if !auth.authenticated && Instant::now() >= next_auth_hint {
                        send(&mut writer,&ui::chat(&auth.prompt()),-1).await?;
                        next_auth_hint = Instant::now() + Duration::from_secs(30);
                    }
                    if let Some((_,start))=pending { ensure!(start.elapsed()<Duration::from_secs(30),"Keepalive timeout"); }
                    else { keep_id+=1; let mut b=packet(0x2b); b.put_i64(keep_id); send(&mut writer,&b,-1).await?; pending=Some((keep_id,Instant::now())); }
                }
            }
        }
    }
}

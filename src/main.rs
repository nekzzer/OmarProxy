use anyhow::Result;
use std::{io::IsTerminal, sync::Arc};
use tokio::{net::TcpListener, sync::RwLock};
use tracing::{info, warn};
mod accounts;
pub mod bots;
mod lobby;
mod network;
mod protocol;
pub mod translation;
mod ui;

use lobby::{physics, player, world};
use network::{backend, connect, proxy};
use player::PlayerManager;
use protocol::nbt;
use translation::v1_21_4::*;
use translation::v26_3::*;
use translation::{registry_map, registry_tags, versions};
use ui::{commands, packet_handler, version_dialog};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_ansi(std::io::stdout().is_terminal())
        .init();
    let accounts = accounts::Accounts::open(
        std::env::var_os("OMAR_ACCOUNTS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| "data/accounts.json".into()),
    )?;
    if std::env::args().nth(1).as_deref() == Some("--init-admin") {
        use std::io::Read;
        let mut password = String::new();
        std::io::stdin().take(128).read_to_string(&mut password)?;
        accounts.bootstrap_admin(password.trim_end_matches(['\r', '\n']))?;
        info!("Administrator account created");
        return Ok(());
    }
    let account_limits = accounts.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(5));
        loop {
            tick.tick().await;
            for (owner, limit) in account_limits.limits() {
                bots::enforce_limit(&owner, limit);
            }
        }
    });
    let listen = std::env::var("OMAR_LISTEN").unwrap_or_else(|_| "127.0.0.1:25565".into());
    let pm = Arc::new(RwLock::new(PlayerManager::new()));
    let listener = TcpListener::bind(&listen).await?;
    if std::env::var("OMAR_PROXY_AUTO_REFRESH").as_deref() != Ok("0") {
        bots::start_proxy_refresh();
    }
    info!("OmarProxy • Minecraft Java 1.21.11 • самостоятельное лобби • {listen}");
    let slots = Arc::new(tokio::sync::Semaphore::new(100));
    loop {
        let (client, addr) = listener.accept().await?;
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let pm = pm.clone();
        let accounts = accounts.clone();
        tokio::spawn(async move {
            let _permit = permit;
            if let Err(e) = proxy::serve(client, pm, accounts).await {
                if crate::ui::errors::is_disconnect(&e) {
                    tracing::debug!("{addr}: клиент отключился: {e:#}");
                } else {
                    warn!("{addr}: {}", crate::ui::errors::describe(&e));
                }
            }
        });
    }
}

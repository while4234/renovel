use std::{env, net::SocketAddr};

use runtime_contracts::HostKind;
use runtime_core::RuntimeService;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bind = env::var("RENOVEL_BIND")
        .unwrap_or_else(|_| "127.0.0.1:4317".to_owned())
        .parse::<SocketAddr>()?;

    eprintln!("renovel web host listening on http://{bind}");
    renovel_server::serve(bind, RuntimeService::new(HostKind::Web)).await?;
    Ok(())
}

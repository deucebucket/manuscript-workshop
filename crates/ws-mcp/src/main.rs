mod client;
mod tools;

use client::AgentClient;
use rmcp::ServiceExt;
use tools::Workshop;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let server = Workshop::new(AgentClient::from_env()?);
    let service = server.serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;
    Ok(())
}

mod account_models;
mod accounts;
mod active_compaction;
mod api;
mod history_pricing;
mod host;
mod key_models;
mod management;
mod model_priority;
mod model_ua;
mod pricing;
mod sources;
mod state;

use gateway_plugin_sdk::client::{PluginBuilder, PluginSession, SessionConfig, SessionError};
use std::sync::Arc;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let session = PluginSession::accept(
        tokio::io::stdin(),
        tokio::io::stdout(),
        SessionConfig::default(),
    )
    .await?;
    let builder = PluginBuilder::from_json(include_bytes!("../plugin.json"))?;
    if session.handshake().plugin_id != "kazeliu.cpr-data-toolkit" {
        return Err(SessionError::Handshake.into());
    }
    let sources = Arc::new(sources::SourceStore::default());
    let logs = Arc::new(model_ua::RequestLogs::default());
    let priority_logs = Arc::new(model_priority::logs::Logs::default());
    let scheduling_logs = Arc::clone(&priority_logs);
    let observation_logs = Arc::clone(&priority_logs);
    let middleware_logs = Arc::clone(&logs);
    let compaction = Arc::new(active_compaction::Runtime::default());
    let compaction_middleware = Arc::clone(&compaction);
    let cleanup = Arc::clone(&sources);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            interval.tick().await;
            cleanup.expire().await;
        }
    });
    let plugin = builder
        .on(
            gateway_plugin_sdk::client::methods::STATE_MIGRATE,
            |call| async move {
                state::migrate(call.request).map(gateway_plugin_sdk::client::TypedReply::new)
            },
        )?
        .on(
            gateway_plugin_sdk::client::methods::SCHEDULE_ACCOUNT,
            move |call| {
                let logs = Arc::clone(&scheduling_logs);
                async move { model_priority::schedule(&logs, call).await }
            },
        )?
        .on(gateway_plugin_sdk::client::methods::OBSERVE, move |call| {
            let logs = Arc::clone(&observation_logs);
            async move {
                if let gateway_plugin_sdk::call::observation::Event::RequestCompleted(event) =
                    call.request
                {
                    logs.completed(&event).await;
                }
                Ok(gateway_plugin_sdk::client::TypedReply::new(
                    gateway_plugin_sdk::client::Empty {},
                ))
            }
        })?
        .middleware(move |call: gateway_plugin_sdk::client::MiddlewareCall| {
            let logs = Arc::clone(&middleware_logs);
            let compaction = Arc::clone(&compaction_middleware);
            async move {
                match call {
                    gateway_plugin_sdk::client::MiddlewareCall::Outbound(call) => {
                        model_ua::outbound(&logs, *call).await.map(Into::into)
                    }
                    gateway_plugin_sdk::client::MiddlewareCall::Request(call)
                        if call.context.stage == gateway_plugin_sdk::Stage::Attempt =>
                    {
                        active_compaction::middleware(compaction, *call)
                            .await
                            .map(Into::into)
                    }
                    gateway_plugin_sdk::client::MiddlewareCall::Request(call) => {
                        key_models::middleware(*call).await.map(Into::into)
                    }
                    call => call.forward().await,
                }
            }
        })?
        .management(management::registration(), move |call| {
            let sources = Arc::clone(&sources);
            let logs = Arc::clone(&logs);
            let priority_logs = Arc::clone(&priority_logs);
            let compaction = Arc::clone(&compaction);
            async move {
                management::handle(
                    management::Context {
                        sources: &sources,
                        logs: &logs,
                        priority_logs: &priority_logs,
                        compaction: &compaction,
                    },
                    call,
                )
                .await
            }
        })?
        .build()?;
    session.run(plugin).await?;
    Ok(())
}

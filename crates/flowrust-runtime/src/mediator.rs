use std::{
    any::{Any, TypeId},
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::Arc,
};

use async_trait::async_trait;

use crate::error::ApiError;

/// Representa un comando que muta estado en la aplicación.
pub trait Command: Send + Sync + 'static {
    type Response: Send + 'static;
}

/// Representa una consulta de solo lectura.
pub trait Query: Send + Sync + 'static {
    type Response: Send + 'static;
}

#[async_trait]
pub trait CommandHandler<C: Command>: Send + Sync + 'static {
    async fn handle(&self, cmd: C) -> Result<C::Response, ApiError>;
}

#[async_trait]
pub trait QueryHandler<Q: Query>: Send + Sync + 'static {
    async fn handle(&self, query: Q) -> Result<Q::Response, ApiError>;
}

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
type ErasedFn = Box<
    dyn Fn(Box<dyn Any + Send>) -> BoxFuture<'static, Result<Box<dyn Any + Send>, ApiError>>
        + Send
        + Sync,
>;

/// Mediador modular para desacoplar endpoints HTTP de la lógica de negocio.
#[derive(Default)]
pub struct Mediator {
    commands: HashMap<TypeId, ErasedFn>,
    queries: HashMap<TypeId, ErasedFn>,
}

impl Mediator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_command<C, H>(&mut self, handler: H)
    where
        C: Command,
        H: CommandHandler<C>,
    {
        let handler = Arc::new(handler);
        self.commands.insert(
            TypeId::of::<C>(),
            Box::new(move |boxed_cmd: Box<dyn Any + Send>| {
                let handler = Arc::clone(&handler);
                Box::pin(async move {
                    let cmd = *boxed_cmd
                        .downcast::<C>()
                        .map_err(|_| ApiError::internal("Tipo de Command incompatible"))?;
                    let res = handler.handle(cmd).await?;
                    Ok(Box::new(res) as Box<dyn Any + Send>)
                })
            }),
        );
    }

    pub fn register_query<Q, H>(&mut self, handler: H)
    where
        Q: Query,
        H: QueryHandler<Q>,
    {
        let handler = Arc::new(handler);
        self.queries.insert(
            TypeId::of::<Q>(),
            Box::new(move |boxed_query: Box<dyn Any + Send>| {
                let handler = Arc::clone(&handler);
                Box::pin(async move {
                    let query = *boxed_query
                        .downcast::<Q>()
                        .map_err(|_| ApiError::internal("Tipo de Query incompatible"))?;
                    let res = handler.handle(query).await?;
                    Ok(Box::new(res) as Box<dyn Any + Send>)
                })
            }),
        );
    }

    pub async fn send<C: Command>(&self, cmd: C) -> Result<C::Response, ApiError> {
        let handler = self.commands.get(&TypeId::of::<C>()).ok_or_else(|| {
            ApiError::internal(format!(
                "No existe CommandHandler registrado para {}",
                std::any::type_name::<C>()
            ))
        })?;

        let boxed = handler(Box::new(cmd)).await?;
        boxed
            .downcast::<C::Response>()
            .map(|b| *b)
            .map_err(|_| ApiError::internal("Respuesta de CommandHandler incompatible"))
    }

    pub async fn query<Q: Query>(&self, query: Q) -> Result<Q::Response, ApiError> {
        let handler = self.queries.get(&TypeId::of::<Q>()).ok_or_else(|| {
            ApiError::internal(format!(
                "No existe QueryHandler registrado para {}",
                std::any::type_name::<Q>()
            ))
        })?;

        let boxed = handler(Box::new(query)).await?;
        boxed
            .downcast::<Q::Response>()
            .map(|b| *b)
            .map_err(|_| ApiError::internal("Respuesta de QueryHandler incompatible"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct PingCmd {
        value: i64,
    }

    impl Command for PingCmd {
        type Response = i64;
    }

    struct PingHandler;

    #[async_trait]
    impl CommandHandler<PingCmd> for PingHandler {
        async fn handle(&self, cmd: PingCmd) -> Result<i64, ApiError> {
            Ok(cmd.value + 1)
        }
    }

    struct EchoQuery {
        text: String,
    }

    impl Query for EchoQuery {
        type Response = String;
    }

    struct EchoHandler;

    #[async_trait]
    impl QueryHandler<EchoQuery> for EchoHandler {
        async fn handle(&self, query: EchoQuery) -> Result<String, ApiError> {
            Ok(format!("echo:{}", query.text))
        }
    }

    #[tokio::test]
    async fn mediator_dispatches_commands_and_queries() {
        let mut mediator = Mediator::new();
        mediator.register_command(PingHandler);
        mediator.register_query(EchoHandler);

        let cmd_res = mediator.send(PingCmd { value: 41 }).await.unwrap();
        assert_eq!(cmd_res, 42);

        let query_res = mediator
            .query(EchoQuery {
                text: "hola".to_string(),
            })
            .await
            .unwrap();
        assert_eq!(query_res, "echo:hola");
    }
}

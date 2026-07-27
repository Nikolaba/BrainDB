use std::error::Error;
use std::fs::File;
use std::io::{self, BufReader};
use std::sync::Mutex;

use actix_cors::Cors;
use actix_web::dev::{Server, ServerHandle};
use actix_web::http::header;
use actix_web::{middleware, web, App, HttpServer};
use rustls::ServerConfig as RustlsServerConfig;
use rustls_pemfile::{certs, private_key};
use tokio::sync::watch;

use crate::access;
use crate::agent::session::SessionManager;
use crate::api;
use crate::database::config::{GeneratedEndpointListenerConfig, ServerConfig};
use crate::database::manager::DatabaseManager;
use crate::distributed::health::ClusterRuntime;
use crate::user_endpoints;

type DynShutdownError = Box<dyn Error + Send + Sync>;

pub async fn start_web_server() -> Result<(), Box<dyn Error>> {
    println!("Starting BrainDB Web Server...");

    let db_manager = DatabaseManager::load_or_new("brain_config.json");

    let server_config = db_manager.config.server.clone();
    let db_manager_data = web::Data::new(Mutex::new(db_manager));
    let session_manager_data = web::Data::new(Mutex::new(SessionManager::default()));
    let cluster_runtime_data =
        web::Data::new(Mutex::new(ClusterRuntime::single_node(1)));
    let (tcp_shutdown_tx, tcp_shutdown_rx) = watch::channel(false);

    print_server_banner(&server_config);

    let http_server = build_http_listener(
        db_manager_data.clone(),
        session_manager_data.clone(),
        cluster_runtime_data.clone(),
        server_config.clone(),
    )?;
    let http_handle = http_server.handle();

    let generated_server = if server_config.generated_user_endpoints.enabled {
        let generated_server = build_generated_endpoint_listener(
            db_manager_data.clone(),
            server_config.generated_user_endpoints.clone(),
        )?;
        Some(generated_server)
    } else {
        None
    };
    let generated_handle = generated_server.as_ref().map(|server| server.handle());

    let shutdown_future = handle_shutdown_signal(
        db_manager_data.clone(),
        http_handle,
        generated_handle,
        tcp_shutdown_tx,
    );

    match (generated_server, server_config.tcp_enabled) {
        (Some(generated_server), true) => {
            tokio::try_join!(
                run_server(http_server, "Web listener"),
                run_server(generated_server, "Generated endpoint listener"),
                run_tcp_server(
                    db_manager_data.clone(),
                    server_config.clone(),
                    tcp_shutdown_rx.clone(),
                ),
                shutdown_future,
            )
            .map_err(|error| -> Box<dyn Error> { error })?;
        }
        (Some(generated_server), false) => {
            tokio::try_join!(
                run_server(http_server, "Web listener"),
                run_server(generated_server, "Generated endpoint listener"),
                shutdown_future,
            )
            .map_err(|error| -> Box<dyn Error> { error })?;
        }
        (None, true) => {
            tokio::try_join!(
                run_server(http_server, "Web listener"),
                run_tcp_server(
                    db_manager_data.clone(),
                    server_config.clone(),
                    tcp_shutdown_rx.clone(),
                ),
                shutdown_future,
            )
            .map_err(|error| -> Box<dyn Error> { error })?;
        }
        (None, false) => {
            tokio::try_join!(run_server(http_server, "Web listener"), shutdown_future)
                .map_err(|error| -> Box<dyn Error> { error })?;
        }
    }

    Ok(())
}

fn build_generated_endpoint_listener(
    db_manager_data: web::Data<Mutex<DatabaseManager>>,
    listener_config: GeneratedEndpointListenerConfig,
) -> Result<Server, Box<dyn Error>> {
    let public_server = HttpServer::new(move || {
        let cors = Cors::default()
            .allow_any_origin()
            .allowed_methods(vec!["GET"])
            .allowed_headers(vec![
                header::AUTHORIZATION,
                header::ACCEPT,
                header::CONTENT_TYPE,
            ])
            .max_age(3600);

        App::new()
            .wrap(cors)
            .wrap(middleware::Logger::default())
            .app_data(db_manager_data.clone())
            .configure(user_endpoints::configure_public)
    })
    .disable_signals();

    if listener_config.https_enabled {
        let tls_config = load_rustls_config(
            &listener_config.tls_cert_path,
            &listener_config.tls_key_path,
        )?;
        Ok(public_server
            .bind_rustls_0_23(
                (listener_config.host.as_str(), listener_config.port),
                tls_config,
            )?
            .run())
    } else {
        Ok(public_server
            .bind((listener_config.host.as_str(), listener_config.port))?
            .run())
    }
}

fn build_http_listener(
    db_manager_data: web::Data<Mutex<DatabaseManager>>,
    session_manager_data: web::Data<Mutex<SessionManager>>,
    cluster_runtime_data: web::Data<Mutex<ClusterRuntime>>,
    server_config: ServerConfig,
) -> Result<Server, Box<dyn Error>> {
    let http_server = HttpServer::new(move || {
        let cors = Cors::default()
            .allow_any_origin()
            .allowed_methods(vec!["GET", "POST", "PUT", "DELETE"])
            .allowed_headers(vec![
                header::AUTHORIZATION,
                header::ACCEPT,
                header::CONTENT_TYPE,
            ])
            .max_age(3600);

        App::new()
            .wrap(cors)
            .wrap(middleware::Logger::default())
            .wrap(
                middleware::DefaultHeaders::new()
                    .add((header::CACHE_CONTROL, "no-cache, no-store, must-revalidate")),
            )
            .app_data(db_manager_data.clone())
            .app_data(session_manager_data.clone())
            .app_data(cluster_runtime_data.clone())
            .configure(api::configure)
            .service(actix_files::Files::new("/", "./web").index_file("index.html"))
    })
    .disable_signals();

    if server_config.https_enabled {
        let tls_config =
            load_rustls_config(&server_config.tls_cert_path, &server_config.tls_key_path)?;
        Ok(http_server
            .bind_rustls_0_23(
                (server_config.https_host.as_str(), server_config.https_port),
                tls_config,
            )?
            .run())
    } else {
        Ok(http_server
            .bind((server_config.https_host.as_str(), server_config.https_port))?
            .run())
    }
}

async fn handle_shutdown_signal(
    db_manager_data: web::Data<Mutex<DatabaseManager>>,
    http_handle: ServerHandle,
    generated_handle: Option<ServerHandle>,
    tcp_shutdown_tx: watch::Sender<bool>,
) -> Result<(), DynShutdownError> {
    tokio::signal::ctrl_c().await.map_err(|error| {
        Box::new(io::Error::other(format!(
            "Failed to listen for shutdown signal: {}",
            error
        ))) as DynShutdownError
    })?;

    println!("Shutdown signal received. Stopping BrainDB web listeners...");

    let _ = tcp_shutdown_tx.send(true);
    http_handle.stop(true).await;

    if let Some(handle) = generated_handle {
        handle.stop(true).await;
    }

    println!("Saving all databases before exit...");

    let mut db_manager = db_manager_data.get_ref().lock().unwrap();
    db_manager.save_all().map_err(|error| {
        Box::new(io::Error::other(format!(
            "Failed to save databases during shutdown: {}",
            error
        ))) as DynShutdownError
    })?;

    println!("All databases saved.");

    Ok(())
}

async fn run_server(server: Server, listener_name: &'static str) -> Result<(), DynShutdownError> {
    server.await.map_err(|error| {
        Box::new(io::Error::other(format!(
            "{} exited with error: {}",
            listener_name, error
        ))) as DynShutdownError
    })?;

    Ok(())
}

async fn run_tcp_server(
    db_manager_data: web::Data<Mutex<DatabaseManager>>,
    server_config: ServerConfig,
    tcp_shutdown_rx: watch::Receiver<bool>,
) -> Result<(), DynShutdownError> {
    access::server::start_tcp_server_with_shutdown(db_manager_data, server_config, tcp_shutdown_rx)
        .await
        .map_err(|error| {
            Box::new(io::Error::other(format!(
                "TCP listener exited with error: {}",
                error
            ))) as DynShutdownError
        })?;

    Ok(())
}

pub fn load_rustls_config(
    cert_path: &str,
    key_path: &str,
) -> Result<RustlsServerConfig, Box<dyn Error>> {
    let cert_file = File::open(cert_path)?;
    let key_file = File::open(key_path)?;

    let cert_chain = certs(&mut BufReader::new(cert_file)).collect::<Result<Vec<_>, _>>()?;
    let private_key = private_key(&mut BufReader::new(key_file))?
        .ok_or_else(|| format!("No private key found in '{}'", key_path))?;

    let tls_config = RustlsServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(cert_chain, private_key)?;

    Ok(tls_config)
}

fn print_server_banner(server_config: &ServerConfig) {
    let web_scheme = if server_config.https_enabled {
        "https"
    } else {
        "http"
    };
    println!(
        "Web server starting at {}://{}:{}",
        web_scheme, server_config.https_host, server_config.https_port
    );
    if server_config.https_enabled {
        println!(
            "TLS certificate: {} | key: {}",
            server_config.tls_cert_path, server_config.tls_key_path
        );
    } else {
        println!("HTTPS is disabled in brain_config.json; using HTTP fallback.");
    }

    if server_config.tcp_enabled {
        println!(
            "TCP application listener starting at {}:{}",
            server_config.tcp_host, server_config.tcp_port
        );
    } else {
        println!("TCP application listener is disabled.");
    }

    if server_config.generated_user_endpoints.enabled {
        let scheme = if server_config.generated_user_endpoints.https_enabled {
            "https"
        } else {
            "http"
        };
        println!(
            "Generated endpoint listener starting at {}://{}:{}",
            scheme,
            server_config.generated_user_endpoints.host,
            server_config.generated_user_endpoints.port
        );
    } else {
        println!("Generated endpoint listener is disabled.");
    }
}

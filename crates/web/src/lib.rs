//! La interfaz web de Kento: un servidor que solo atiende a este equipo.
//!
//! Las pantallas van dentro del programa y no cargan nada de internet. Para entrar hace
//! falta la dirección de [`Server::url`], o la de [`Server::entry_url`], que vale una sola vez.

mod api;
mod door;
mod drive;
mod error;
mod guard;
mod views;

use std::{
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use kento_core::{Extractor, Library};
use kento_drive_sync::DriveConfig;
use tokio::runtime::Runtime;

pub use error::WebError;

/// El panel de Kento para Google Docs. Se pega en el documento, y allí es quien pone las citas.
pub const DOCS_PANEL: &str = concat!(
    include_str!("../assets/docs/panel.gs"),
    "\nconst PANEL = String.raw`",
    include_str!("../assets/docs/panel.html"),
    "`;\n"
);

/// El puerto donde el panel busca a Kento. Son las teclas de KNTO en un teléfono.
pub const PANEL_PORT: u16 = 5686;

/// Lo que comparten todas las peticiones.
struct App {
    root: PathBuf,
    /// Uno para todos: así respeta el ritmo que pide cada servicio.
    extractor: Arc<dyn Extractor + Send + Sync>,
    guard: guard::Guard,
    panel_port: u16,
    drive: drive::Connection,
}

/// Qué necesita la interfaz además de la biblioteca.
pub struct Options {
    /// Cero para que lo elija el sistema.
    pub port: u16,
    /// Donde lo busca el panel de Google Docs: [`PANEL_PORT`]. Si está ocupado, se espera a que
    /// se libre.
    pub panel_port: u16,
    pub extractor: Arc<dyn Extractor + Send + Sync>,
    /// Dónde se guarda la sesión de Google.
    pub session_file: PathBuf,
    pub drive: DriveConfig,
}

/// La interfaz lista para usarse.
pub struct Server {
    listener: TcpListener,
    app: Arc<App>,
}

impl Server {
    /// Reserva el puerto. Crea la biblioteca si no existe.
    pub fn bind(root: &Path, options: Options) -> Result<Self, WebError> {
        Library::open(root)?;
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, options.port)).map_err(|source| {
                WebError::Port {
                    port: options.port,
                    source,
                }
            })?;
        let port = listener.local_addr().map_err(WebError::Serve)?.port();
        let guard = guard::Guard::new(port)?;
        Ok(Self {
            listener,
            app: Arc::new(App {
                root: root.to_owned(),
                extractor: options.extractor,
                guard,
                panel_port: options.panel_port,
                drive: drive::Connection {
                    session_file: options.session_file,
                    config: options.drive,
                    activity: Mutex::default(),
                },
            }),
        })
    }

    /// La dirección de Kento mientras esté abierto. Quien la tenga puede entrar.
    pub fn url(&self) -> String {
        self.app.guard.url()
    }

    /// La que se le da al navegador para que lleve a la otra. Vale una sola vez, porque los demás
    /// usuarios del equipo ven con qué se ejecuta cada programa.
    pub fn entry_url(&self) -> String {
        self.app.guard.entry_url()
    }

    /// Atiende hasta que se pulse Ctrl-C.
    pub fn run(self) -> Result<(), WebError> {
        self.run_until(async {
            // Sin Ctrl-C que escuchar, se atiende hasta que cierren el programa.
            if tokio::signal::ctrl_c().await.is_err() {
                std::future::pending::<()>().await;
            }
        })
    }

    /// Atiende hasta que termine `stop`.
    pub fn run_until(
        self,
        stop: impl Future<Output = ()> + Send + 'static,
    ) -> Result<(), WebError> {
        let runtime = Runtime::new().map_err(WebError::Serve)?;
        let result = runtime.block_on(async {
            self.listener.set_nonblocking(true)?;
            let listener = tokio::net::TcpListener::from_std(self.listener)?;
            let serving = axum::serve(listener, api::router(Arc::clone(&self.app)));
            tokio::select! {
                result = serving => result,
                result = door::serve(Arc::clone(&self.app)) => result,
                () = stop => Ok(()),
            }
        });
        // Lo que quede a medias se puede cortar: la base no se corrompe, y los respaldos
        // siguen donde se quedaron.
        runtime.shutdown_timeout(Duration::from_millis(500));
        result.map_err(WebError::Serve)
    }
}

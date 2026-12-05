//! Fenêtre de l'installateur : sans bordure Windows, transparente (coins
//! arrondis dessinés par la page), 860 × 540, centrée, déplaçable par sa
//! barre de titre maison. Une seule WebView2 : la page embarquée
//! (`ui/setup.html`), servie par le protocole `nyxsetup`, sans navigation,
//! fenêtre, téléchargement ni permission. Installation et désinstallation
//! tournent sur un fil à part, qui envoie la vraie progression.

use std::borrow::Cow;
use std::path::Path;

use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows};
use tao::window::{Icon, Theme, WindowBuilder};
use wry::http::{header, Request, Response};
use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder, WebViewBuilderExtWindows};

use crate::args::{Args, Mode};
use crate::install;
use crate::ipc::{self, In, Out};
use crate::payload;
use crate::plan::{self, Places};

const WIDTH: f64 = 860.0;
const HEIGHT: f64 = 540.0;

enum UserEvent {
    /// Message de la page.
    Page(In),
    /// Page chargée : la fenêtre peut apparaître (pas d'éclair blanc).
    Loaded,
    Progress(f32, String),
    Finished(Result<(), String>),
}

fn init_message(args: &Args, places: &Places) -> Out {
    let install = args.mode == Mode::Install;
    let browsers = || {
        crate::browsers::present(Some(&places.local_appdata), places.appdata.as_deref(), Path::is_dir)
    };
    Out::Init {
        mode: if install { "install" } else { "uninstall" },
        version: plan::display_version(super::version()),
        size_mo: payload::EMBEDDED.map(|e| e.size_mo()).unwrap_or(0),
        upgrade: places.upgrade(Path::is_file),
        browsers: if install { browsers() } else { Vec::new() },
        error: (install && payload::EMBEDDED.is_none()).then(|| payload::MISSING.to_owned()),
    }
}

/// Réponse du protocole `nyxsetup` : la page seule, GET seulement.
fn respond(request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let page = (request.method() == wry::http::Method::GET).then(|| ipc::page_for(request.uri().path())).flatten();
    let builder = Response::builder()
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-store");
    let response = match page {
        Some(html) => builder
            .status(200)
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header(header::CONTENT_SECURITY_POLICY, ipc::CSP)
            .body(Cow::Borrowed(html.as_bytes())),
        None => builder.status(404).body(Cow::Borrowed(&b""[..])),
    };
    response.unwrap_or_else(|_| Response::new(Cow::Borrowed(&b""[..])))
}

/// Lance l'installation ou la désinstallation sur un fil à part.
fn start_work(proxy: &EventLoopProxy<UserEvent>, places: &Places, job: Job) {
    let proxy = proxy.clone();
    let places = places.clone();
    std::thread::spawn(move || {
        let mut os = super::Windows;
        let p = proxy.clone();
        let mut progress = move |v: f32, step: &str| {
            let _ = p.send_event(UserEvent::Progress(v, step.to_owned()));
        };
        let result = match job {
            Job::Install(options) => {
                let me = std::env::current_exe().ok();
                install::install(
                    &places,
                    &options,
                    super::version(),
                    &mut super::unpack_payload,
                    me.as_deref(),
                    &mut os,
                    &mut progress,
                )
            }
            Job::Uninstall { keep_data } => install::uninstall(&places, keep_data, &mut os, &mut progress),
        };
        let _ = proxy.send_event(UserEvent::Finished(result));
    });
}

enum Job {
    Install(plan::Options),
    Uninstall { keep_data: bool },
}

/// Ouvre la fenêtre ; ne revient qu'en cas d'erreur de création.
pub fn run(args: Args, places: Places) -> Result<(), String> {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let icon = Icon::from_resource(1, None).ok();
    let size = LogicalSize::new(WIDTH, HEIGHT);
    let title = if args.mode == Mode::Install { "Installation de Nyx" } else { "Désinstallation de Nyx" };
    let mut builder = WindowBuilder::new()
        .with_title(title)
        .with_inner_size(size)
        .with_resizable(false)
        .with_maximizable(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_theme(Some(Theme::Dark))
        .with_visible(false)
        .with_window_icon(icon.clone())
        .with_taskbar_icon(icon);
    if let Some(m) = event_loop.primary_monitor() {
        let px: PhysicalSize<i32> = size.to_physical(m.scale_factor());
        let (pos, ms) = (m.position(), m.size());
        let x = pos.x + (ms.width as i32 - px.width) / 2;
        let y = pos.y + (ms.height as i32 - px.height) / 2;
        builder = builder.with_position(PhysicalPosition::new(x.max(pos.x), y.max(pos.y)));
    }
    let window = builder.build(&event_loop).map_err(|e| format!("fenêtre : {e}"))?;

    let mut context = WebContext::new(Some(super::webview_dir()));
    let ipc_proxy = proxy.clone();
    let load_proxy = proxy.clone();
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(ipc::ORIGIN)
        .with_https_scheme(true)
        .with_transparent(true)
        .with_theme(wry::Theme::Dark)
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_custom_protocol("nyxsetup".into(), |_, request| respond(&request))
        .with_ipc_handler(move |request: Request<String>| {
            if !ipc::is_page(&request.uri().to_string()) {
                return;
            }
            if let Some(msg) = In::parse(request.body()) {
                let _ = ipc_proxy.send_event(UserEvent::Page(msg));
            }
        })
        .with_navigation_handler(|url| ipc::is_page(&url))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_permission_handler(|_| wry::PermissionResponse::Deny)
        .with_on_page_load_handler(move |event, _| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = load_proxy.send_event(UserEvent::Loaded);
            }
        })
        .build(&window)
        .map_err(|e| format!("WebView2 : {e}"))?;

    let send = move |out: Out| {
        let _ = webview.evaluate_script(&out.script());
    };
    let mut busy = false;
    let mut installed = false;
    let mut shown = false;
    let mut visible = true;
    let quit = move |control_flow: &mut ControlFlow| {
        super::cleanup_on_exit(&args, true);
        *control_flow = ControlFlow::Exit;
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        // Le contexte WebView2 vit aussi longtemps que la boucle.
        let _ = &context;
        match event {
            Event::UserEvent(UserEvent::Loaded) if !shown => {
                shown = true;
                window.set_visible(true);
                window.set_focus();
            }
            Event::UserEvent(UserEvent::Page(msg)) => match msg {
                In::Ready => send(init_message(&args, &places)),
                In::Drag => {
                    let _ = window.drag_window();
                }
                In::Close if !busy => quit(control_flow),
                In::Install { options } if args.mode == Mode::Install && !busy && payload::EMBEDDED.is_some() => {
                    busy = true;
                    start_work(&proxy, &places, Job::Install(options));
                }
                In::Uninstall { keep_data } if args.mode == Mode::Uninstall && !busy => {
                    busy = true;
                    start_work(&proxy, &places, Job::Uninstall { keep_data });
                }
                In::Launch if installed => match super::launch_nyx(&places) {
                    Ok(()) => quit(control_flow),
                    Err(message) => send(Out::Error { message }),
                },
                _ => {}
            },
            Event::UserEvent(UserEvent::Progress(value, step)) => send(Out::Progress { value, step }),
            Event::UserEvent(UserEvent::Finished(result)) => {
                busy = false;
                match result {
                    Ok(()) => {
                        installed = args.mode == Mode::Install;
                        send(Out::Done);
                    }
                    Err(message) => send(Out::Error { message }),
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } if !busy => quit(control_flow),
            // Réduite (taille nulle) : la scène s'arrête ; de retour : reprend.
            Event::WindowEvent { event: WindowEvent::Resized(s), .. } => {
                let now = s.width > 0 && s.height > 0;
                if now != visible {
                    visible = now;
                    send(Out::Visible { on: now });
                }
            }
            _ => {}
        }
    })
}

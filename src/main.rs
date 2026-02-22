use dioxus::prelude::*;

#[derive(Debug, Clone, Routable, PartialEq)]
#[rustfmt::skip]
enum Route {
    #[layout(Navbar)]
    #[route("/")]
    Home {},
    #[route("/blog/:id")]
    Blog { id: i32 },
}

const FAVICON: Asset = asset!("/assets/favicon.ico");
const MAIN_CSS: Asset = asset!("/assets/main.css");
const HEADER_SVG: Asset = asset!("/assets/header.svg");

#[cfg(feature = "server")]
mod backend {
    use zenoh::Wait;

    pub static SESSION: std::sync::OnceLock<zenoh::Session> = std::sync::OnceLock::new();

    fn zenoh_session_builder() -> impl Fn() -> zenoh::Session {
        || zenoh::open(zenoh::Config::default()).wait().unwrap()
    }

    pub async fn init_server_background_task() {
        SESSION.get_or_init(zenoh_session_builder());

        let queryable = SESSION
            .get()
            .unwrap()
            .declare_queryable("hallo/**")
            .callback(|query| {
                let joined = query.key_expr().split("/").skip(1).collect::<String>();
                let reply = format!("Hello {}", joined);
                query.reply(query.key_expr(), &reply).wait().unwrap();
            })
            .await
            .unwrap();

        let publisher = SESSION
            .get()
            .unwrap()
            .declare_publisher("hallo/pub")
            .await
            .unwrap();

        let mut counter = 1;
        loop {
            publisher.put(counter.to_string()).await.unwrap();
            println!("Hello from Zenoh task");
            tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
            counter += 1;
        }
    }
}

fn main() {
    #[cfg(feature = "server")]
    {
        let middleware_runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("middleware-pool")
            .enable_all()
            .build()
            .expect("Failed to create middleware runtime");

        let dioxus_rt = tokio::runtime::Builder::new_current_thread()
            .thread_name("dioxus-pool")
            .enable_all()
            .build()
            .expect("Failed to create dioxus runtime");

        middleware_runtime.spawn(async move { backend::init_server_background_task().await });

        dioxus_rt.block_on(async move {
            launch_server().await;
        });
    }

    #[cfg(not(feature = "server"))]
    {
        // Standard client-side launch
        dioxus::launch(App);
    }
}

#[cfg(feature = "server")]
async fn launch_server() {
    use axum::{
        response::{IntoResponse, Response},
        Router,
    };
    use dioxus::prelude::*;

    let address = dioxus::cli_config::fullstack_address_or_localhost();

    let router = Router::new().serve_dioxus_application(ServeConfig::default(), App);

    let listener = tokio::net::TcpListener::bind(address).await.unwrap();
    axum::serve(listener, router).await.unwrap();
}

#[component]
fn App() -> Element {
    rsx! {
        document::Link { rel: "icon", href: FAVICON }
        document::Link { rel: "stylesheet", href: MAIN_CSS }
        Router::<Route> {}
    }
}

#[component]
pub fn Hero() -> Element {
    rsx! {
        div {
            id: "hero",
            img { src: HEADER_SVG, id: "header" }
            div { id: "links",
                a { href: "https://dioxuslabs.com/learn/0.7/", "📚 Learn Dioxus" }
                a { href: "https://dioxuslabs.com/awesome", "🚀 Awesome Dioxus" }
                a { href: "https://github.com/dioxus-community/", "📡 Community Libraries" }
                a { href: "https://github.com/DioxusLabs/sdk", "⚙️ Dioxus Development Kit" }
                a { href: "https://marketplace.visualstudio.com/items?itemName=DioxusLabs.dioxus", "💫 VSCode Extension" }
                a { href: "https://discord.gg/XgGxMSkvUM", "👋 Community Discord" }
            }
        }
    }
}

/// Home page
#[component]
fn Home() -> Element {
    rsx! {
        Hero {}
        Echo {}
    }
}

/// Blog page
#[component]
pub fn Blog(id: i32) -> Element {
    rsx! {
        div {
            id: "blog",

            // Content
            h1 { "This is blog #{id}!" }
            p { "In blog #{id}, we show how the Dioxus router works and how URL parameters can be passed as props to our route components." }

            // Navigation links
            Link {
                to: Route::Blog { id: id - 1 },
                "Previous"
            }
            span { " <---> " }
            Link {
                to: Route::Blog { id: id + 1 },
                "Next"
            }
        }
    }
}

/// Shared navbar component.
#[component]
fn Navbar() -> Element {
    rsx! {
        div {
            id: "navbar",
            Link {
                to: Route::Home {},
                "Home"
            }
            Link {
                to: Route::Blog { id: 1 },
                "Blog"
            }
        }

        Outlet::<Route> {}
    }
}

/// Echo component that demonstrates fullstack server functions.
#[component]
fn Echo() -> Element {
    let mut response = use_signal(|| String::new());
    let mut input = use_signal(|| String::new());

    rsx! {
        div {
            id: "echo",
            h4 { "ServerFn Echo" }
            input {
                placeholder: "Type here to echo...",
                oninput: move |e| {
                     input.set(e.value().to_string())
                    }
            }
            button {
                onclick: move |_| async move {
                    let data = get_value(input()).await.unwrap();
                    response.set(data);
                },
                "Submit"
            }

            if !response().is_empty() {
                p {
                    "Server echoed: "
                    i { "{response}" }
                }
            }
        }
    }
}

#[put("/api/zenoh")]
async fn get_value(keyexpr: String) -> Result<String, ServerFnError> {
    let fmt_err = |e| -> ServerFnError {
        ServerFnError::ServerError {
            message: format!("Zenoh error: {}", e).into(),
            code: 500,
            details: None,
        }
    };
    debug!("Keyexpr: {}", keyexpr);
    let res = backend::SESSION
        .get()
        .unwrap()
        .get(keyexpr)
        .await
        .map_err(fmt_err)?;

    for reply in res {
        let sample = reply.into_result().unwrap();
        return Ok(sample.payload().try_to_string().unwrap().to_string());
    }

    Err(ServerFnError::ServerError {
        message: "No answer".into(),
        code: 500,
        details: None,
    })
}

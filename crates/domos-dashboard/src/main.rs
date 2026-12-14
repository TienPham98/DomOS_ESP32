mod api;

use domos_protocol::{ClockMode, ClockStyle, MediaType, Photo, Wallpaper};
use leptos::prelude::*;
use leptos_router::components::{Route, Router, Routes, A};
use leptos_router::path;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlInputElement;

#[component]
fn Sidebar() -> impl IntoView {
    view! {
        <aside class="w-60 shrink-0 border-r border-slate-800 bg-slate-900/70 p-4 flex flex-col gap-2">
            <div class="px-3 py-2 mb-4">
                <h1 class="text-xl font-bold text-white">"Dom"<span class="text-cyan-400">"OS"</span></h1>
                <p class="text-[11px] text-slate-400 uppercase tracking-widest">"Rust Edition • ES3C28P"</p>
            </div>
            <nav class="flex flex-col gap-1 text-sm">
                <A href="/" attr:class="px-3 py-2 rounded-lg hover:bg-slate-800 text-slate-200">"Dashboard"</A>
                <A href="/photos" attr:class="px-3 py-2 rounded-lg hover:bg-slate-800 text-cyan-300 font-semibold">"My Photos (GIF)"</A>
                <A href="/wallpaper" attr:class="px-3 py-2 rounded-lg hover:bg-slate-800 text-slate-200">"Wallpaper"</A>
                <A href="/themes" attr:class="px-3 py-2 rounded-lg hover:bg-slate-800 text-slate-200">"Theme & Clock"</A>
                <A href="/settings" attr:class="px-3 py-2 rounded-lg hover:bg-slate-800 text-slate-200">"Settings"</A>
            </nav>
        </aside>
    }
}

#[component]
fn DashboardPage() -> impl IntoView {
    let (status_text, set_status_text) = signal("Checking connected ES3C28P board...".to_string());
    Effect::new(move |_| {
        spawn_local(async move {
            match api::fetch_board_status().await {
                Ok(st) => set_status_text.set(format!(
                    "Online: {} ({}) • FW {} • Heap {} KB",
                    st.name,
                    st.board,
                    st.firmware,
                    st.free_heap.unwrap_or(0) / 1024
                )),
                Err(e) => set_status_text.set(format!("Board offline / unavailable: {e}")),
            }
        });
    });

    view! {
        <div class="space-y-6">
            <div>
                <h2 class="text-2xl font-bold text-white">"DomOS Control Center (Rust)"</h2>
                <p class="text-sm text-slate-400 mt-1">"Powered by Rust Axum Core + Rust Voice Gateway + Leptos WASM"</p>
            </div>
            <div class="p-5 rounded-2xl border border-slate-800 bg-slate-900/60">
                <p class="text-xs uppercase tracking-wider text-cyan-400 font-semibold mb-2">"Device Status"</p>
                <p class="text-sm text-slate-200">{status_text}</p>
            </div>
        </div>
    }
}

#[component]
fn MyPhotosPage() -> impl IntoView {
    let (photos, set_photos) = signal(Vec::<Photo>::new());
    let (message, set_message) = signal(Option::<String>::None);

    let reload = move || {
        spawn_local(async move {
            match api::fetch_photos().await {
                Ok(list) => set_photos.set(list),
                Err(e) => set_message.set(Some(format!("Error loading photos: {e}"))),
            }
        });
    };

    Effect::new(move |_| reload());

    let on_upload = move |ev: web_sys::Event| {
        let Some(input) = ev
            .target()
            .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
        else {
            return;
        };
        let Some(files) = input.files() else { return };
        let count = files.length();
        for i in 0..count {
            if let Some(file) = files.get(i) {
                let name = file.name();
                spawn_local(async move {
                    set_message.set(Some(format!("Uploading '{name}'...")));
                    match api::upload_photo(&file).await {
                        Ok(()) => {
                            if let Ok(list) = api::fetch_photos().await {
                                set_photos.set(list);
                            }
                            let _ = api::sync_photos_to_board().await;
                            set_message.set(Some(format!("Uploaded & synced '{name}' to ESP32!")));
                        }
                        Err(e) => set_message.set(Some(format!("Upload error: {e}"))),
                    }
                });
            }
        }
    };

    let on_sync = move |_| {
        spawn_local(async move {
            set_message.set(Some("Syncing My Photos to ESP32...".to_string()));
            match api::sync_photos_to_board().await {
                Ok(()) => set_message.set(Some("My Photos sync queued (10s auto-rotate).".to_string())),
                Err(e) => set_message.set(Some(format!("Sync error: {e}"))),
            }
        });
    };

    view! {
        <div class="space-y-6">
            <div class="flex flex-wrap items-center justify-between gap-4">
                <div>
                    <h2 class="text-2xl font-bold text-white">"My Photos"</h2>
                    <p class="text-sm text-slate-400">"Animated GIF & Static Photo Gallery • Auto-Rotates Every 10s on ESP32"</p>
                </div>
                <button
                    class="px-4 py-2 rounded-xl bg-cyan-500 hover:bg-cyan-400 text-slate-950 font-semibold text-sm transition"
                    on:click=on_sync
                >
                    "Sync to Device"
                </button>
            </div>

            {move || message.get().map(|m| view! {
                <div class="p-3 rounded-xl border border-cyan-500/30 bg-cyan-500/10 text-cyan-300 text-sm">{m}</div>
            })}

            <label class="block p-8 rounded-2xl border-2 border-dashed border-slate-700 hover:border-cyan-500 bg-slate-900/40 text-center cursor-pointer transition">
                <input type="file" accept="image/gif,image/jpeg,image/png,image/*" multiple class="hidden" on:change=on_upload />
                <p class="text-sm font-semibold text-white">"Click to Upload Animated GIFs & Photos"</p>
                <p class="text-xs text-slate-400 mt-1">"Auto-fitted to 320x240 preserving GIF animation"</p>
            </label>

            <div class="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-4 gap-4">
                <For
                    each=move || photos.get()
                    key=|p| p.id.clone()
                    children=move |photo| {
                        let id_push = photo.id.clone();
                        let id_del = photo.id.clone();
                        let is_gif = photo.media_type == MediaType::Gif;
                        let preview_url = if is_gif { photo.url.clone() } else { photo.thumbnail_url.clone() };
                        view! {
                            <div class="rounded-2xl border border-slate-800 bg-slate-900/60 overflow-hidden">
                                <div class="aspect-[4/3] bg-slate-950 relative">
                                    <img src=preview_url alt=photo.name.clone() class="w-full h-full object-cover" />
                                    {if is_gif {
                                        view! { <span class="absolute top-2 left-2 px-2 py-0.5 rounded-full text-[10px] font-bold bg-fuchsia-500 text-white">"GIF"</span> }.into_any()
                                    } else {
                                        view! { <span></span> }.into_any()
                                    }}
                                </div>
                                <div class="p-3 flex items-center justify-between gap-2">
                                    <div class="min-w-0">
                                        <p class="text-xs font-semibold text-white truncate">{photo.name}</p>
                                        <p class="text-[10px] text-cyan-400">{format!("{}x{}", photo.width, photo.height)}</p>
                                    </div>
                                    <div class="flex gap-1">
                                        <button
                                            class="px-2 py-1 rounded bg-cyan-500/20 text-cyan-300 text-xs hover:bg-cyan-500/30"
                                            on:click=move |_| {
                                                let id = id_push.clone();
                                                spawn_local(async move {
                                                    let _ = api::set_board_photo(&id).await;
                                                });
                                            }
                                        >"Show"</button>
                                        <button
                                            class="px-2 py-1 rounded bg-red-500/20 text-red-300 text-xs hover:bg-red-500/30"
                                            on:click=move |_| {
                                                let id = id_del.clone();
                                                spawn_local(async move {
                                                    if api::delete_photo(&id).await.is_ok() {
                                                        if let Ok(list) = api::fetch_photos().await {
                                                            set_photos.set(list);
                                                        }
                                                        let _ = api::sync_photos_to_board().await;
                                                    }
                                                });
                                            }
                                        >"Del"</button>
                                    </div>
                                </div>
                            </div>
                        }
                    }
                />
            </div>
        </div>
    }
}

#[component]
fn WallpaperPage() -> impl IntoView {
    let (wallpapers, set_wallpapers) = signal(Vec::<Wallpaper>::new());
    Effect::new(move |_| {
        spawn_local(async move {
            if let Ok(list) = api::fetch_wallpapers().await {
                set_wallpapers.set(list);
            }
        });
    });

    view! {
        <div class="space-y-6">
            <h2 class="text-2xl font-bold text-white">"Wallpaper Gallery"</h2>
            <div class="grid grid-cols-2 md:grid-cols-4 gap-4">
                <For
                    each=move || wallpapers.get()
                    key=|w| w.id.clone()
                    children=move |wp| {
                        let id = wp.id.clone();
                        view! {
                            <div
                                class="rounded-2xl border border-slate-800 bg-slate-900/60 overflow-hidden cursor-pointer hover:border-cyan-500"
                                on:click=move |_| {
                                    let id = id.clone();
                                    spawn_local(async move { let _ = api::set_board_wallpaper(&id).await; });
                                }
                            >
                                <img src=wp.thumbnail_url alt=wp.name.clone() class="w-full aspect-[4/3] object-cover" />
                                <p class="p-2 text-xs text-white truncate">{wp.name}</p>
                            </div>
                        }
                    }
                />
            </div>
        </div>
    }
}

#[component]
fn ThemesPage() -> impl IntoView {
    let (color, set_color) = signal("#06b6d4".to_string());
    let apply = move |style: ClockStyle| {
        let c = color.get();
        spawn_local(async move {
            let _ = api::update_clock(style, c, ClockMode::Dark).await;
        });
    };

    view! {
        <div class="space-y-6">
            <h2 class="text-2xl font-bold text-white">"Theme & Clock"</h2>
            <div class="flex flex-wrap gap-3">
                <button class="px-4 py-2 rounded-xl bg-slate-800 hover:bg-cyan-600 text-sm" on:click=move |_| apply(ClockStyle::Digital)>"Digital"</button>
                <button class="px-4 py-2 rounded-xl bg-slate-800 hover:bg-cyan-600 text-sm" on:click=move |_| apply(ClockStyle::Minimal)>"Minimal"</button>
                <button class="px-4 py-2 rounded-xl bg-slate-800 hover:bg-cyan-600 text-sm" on:click=move |_| apply(ClockStyle::Analog)>"Analog"</button>
                <button class="px-4 py-2 rounded-xl bg-slate-800 hover:bg-cyan-600 text-sm" on:click=move |_| apply(ClockStyle::Flip)>"Flip"</button>
            </div>
            <input
                type="color"
                prop:value=color
                on:input=move |ev| set_color.set(event_target_value(&ev))
                class="w-16 h-10 rounded bg-transparent cursor-pointer"
            />
        </div>
    }
}

#[component]
fn SettingsPage() -> impl IntoView {
    let (volume, set_volume) = signal(70u8);
    let (brightness, set_brightness) = signal(80u8);
    let save = move |_| {
        let v = volume.get();
        let b = brightness.get();
        spawn_local(async move {
            let _ = api::update_settings(Some(v), Some(b)).await;
        });
    };

    view! {
        <div class="space-y-6 max-w-md">
            <h2 class="text-2xl font-bold text-white">"Device Settings"</h2>
            <div class="space-y-4 p-5 rounded-2xl border border-slate-800 bg-slate-900/60">
                <label class="block text-sm text-slate-300">
                    {move || format!("Speaker Volume: {}%", volume.get())}
                    <input type="range" min="0" max="100" prop:value=volume on:input=move |ev| {
                        if let Ok(v) = event_target_value(&ev).parse::<u8>() { set_volume.set(v); }
                    } class="w-full mt-2" />
                </label>
                <label class="block text-sm text-slate-300">
                    {move || format!("Display Brightness: {}%", brightness.get())}
                    <input type="range" min="0" max="100" prop:value=brightness on:input=move |ev| {
                        if let Ok(v) = event_target_value(&ev).parse::<u8>() { set_brightness.set(v); }
                    } class="w-full mt-2" />
                </label>
                <button class="px-4 py-2 rounded-xl bg-cyan-500 text-slate-950 font-semibold text-sm" on:click=save>
                    "Apply Settings"
                </button>
            </div>
        </div>
    }
}

#[component]
fn App() -> impl IntoView {
    view! {
        <Router>
            <div class="flex min-h-screen">
                <Sidebar />
                <main class="flex-1 p-8 max-w-6xl">
                    <Routes fallback=|| "Page not found">
                        <Route path=path!("/") view=DashboardPage />
                        <Route path=path!("/photos") view=MyPhotosPage />
                        <Route path=path!("/wallpaper") view=WallpaperPage />
                        <Route path=path!("/themes") view=ThemesPage />
                        <Route path=path!("/settings") view=SettingsPage />
                    </Routes>
                </main>
            </div>
        </Router>
    }
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}

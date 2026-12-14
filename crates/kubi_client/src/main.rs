use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use kubi_client::sandbox::LocalSandboxPlugin;
use kubi_client::{KubiClientCorePlugin, KubiClientRenderPlugin};

fn main() {
    // Headless boot for CI: no window, one full app tick, clean exit.
    if std::env::args().any(|arg| arg == "--smoke-test") {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_once()));
        app.add_plugins((
            TransformPlugin,
            StatesPlugin,
            KubiClientCorePlugin,
            LocalSandboxPlugin,
        ));
        app.run();
        return;
    }

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Kubi (M1a)".into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            KubiClientCorePlugin,
            KubiClientRenderPlugin,
            LocalSandboxPlugin,
        ))
        .run();
}

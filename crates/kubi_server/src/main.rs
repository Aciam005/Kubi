use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use kubi_server::KubiServerPlugin;

fn main() {
    let run_once = std::env::args().any(|arg| arg == "--once");

    let mut app = App::new();
    if run_once {
        app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_once()));
    } else {
        app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(
            Duration::from_millis(4),
        )));
    }

    app.add_plugins((
        LogPlugin::default(),
        TransformPlugin,
        StatesPlugin,
        KubiServerPlugin,
    ));

    app.run();
}

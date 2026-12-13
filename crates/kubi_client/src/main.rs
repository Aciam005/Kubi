use bevy::prelude::*;
use kubi_client::{KubiClientCorePlugin, KubiClientRenderPlugin};

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Kubi (M1a)".into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((KubiClientCorePlugin, KubiClientRenderPlugin))
        .run();
}

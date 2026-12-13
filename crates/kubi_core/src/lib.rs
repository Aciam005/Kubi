pub mod chunk;
pub mod collision;
pub mod coords;
pub mod materials;
pub mod mesher;
pub mod raycast;
pub mod worldgen;

use bevy_app::prelude::*;

pub struct KubiCorePlugin;

impl Plugin for KubiCorePlugin {
    fn build(&self, _app: &mut App) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_plugin_builds_headless() {
        let mut app = App::new();
        app.add_plugins(KubiCorePlugin);
        app.update();
    }
}

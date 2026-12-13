use bevy::prelude::*;
use kubi_core::KubiCorePlugin;

pub struct KubiServerPlugin;

impl Plugin for KubiServerPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<KubiCorePlugin>() {
            app.add_plugins(KubiCorePlugin);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_plugin_runs_headless_tick() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, KubiServerPlugin));
        app.update();
    }
}

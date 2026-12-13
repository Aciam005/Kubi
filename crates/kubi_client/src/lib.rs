use bevy::prelude::*;
use kubi_core::KubiCorePlugin;

pub struct KubiClientCorePlugin;

impl Plugin for KubiClientCorePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<KubiCorePlugin>() {
            app.add_plugins(KubiCorePlugin);
        }
    }
}

#[cfg(feature = "render")]
pub struct KubiClientRenderPlugin;

#[cfg(feature = "render")]
impl Plugin for KubiClientRenderPlugin {
    fn build(&self, _app: &mut App) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_core_plugin_runs_headless() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, KubiClientCorePlugin));
        app.update();
    }
}

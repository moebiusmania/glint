#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectKind {
    Static,
    Breathing,
    Spectrum,
    Wave,
    Reactive,
    Starlight,
    Ripple,
    Off,
    Custom,
}

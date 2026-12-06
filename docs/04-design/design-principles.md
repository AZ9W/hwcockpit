Status: Draft | Updated: 2026-11-28

# Design principles

1. **Command centre, not settings dialog.** The main view shows the state of the system at a glance; configuration is one level below.
2. **Everything is alive.** Values, curves and charts update visibly; nothing feels static.
3. **Density with calm.** A lot of information, but a clear hierarchy – dark default theme, few accent colours, numbers in tabular figures.
4. **Direct manipulation.** Drag curve points, assignments by drag and drop, instant preview of the effect.
5. **Honesty.** Hardware limits (lower limits, zero-RPM thresholds) are drawn into the editor, not hidden.
6. **Customisable.** Themes and visibility of sensors belong to the user; the arrangement of the overview is fixed in version 1 (F-054).
7. **Unobtrusive in everyday use.** Tray, mini overlay, no pop-ups; the app is there when it is needed. The one exception is a Windows notification when the emergency rule takes hold, when a high-priority alarm is raised (ADR-0114) or when the service has been unreachable for more than 10 s, once per occasion and switchable in Settings (ADR-0106; `crates/hwcockpit-ui/src/notify.rs`); the first two with Windows' default sound and the long duration, since they mean the machine is not protected as configured (ADR-0245; `Occasion::urgency` in `notify.rs`). Besides those, one hint, once per user: the first time a person closes the window, a notification says that HardwareCockpit keeps running in the notification area and how to get the window back or quit (ADR-0116; `after_close` in `crates/hwcockpit-ui/src/tray.rs`, remembered as `close_hint_shown` in `ui.json`).

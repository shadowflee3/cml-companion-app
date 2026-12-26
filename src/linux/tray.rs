//! The tray icon and its menu, over D-Bus as a StatusNotifierItem. KDE Plasma (SteamOS too), Cinnamon, XFCE and others show
//! it. GNOME needs an extension for it, which Ubuntu has built in. Without it, the app's window offers the same.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use ksni::menu::{CheckmarkItem, StandardItem};
use ksni::{Handle, Icon, MenuItem, ToolTip, TrayMethods};
use tokio::sync::mpsc::UnboundedSender;

use super::{Event, Origin};
use crate::desktop::menu::{Action, Item};
use crate::desktop::status::Mood;
use crate::desktop::APP_NAME;
use crate::icon_draw::draw_icon;

/// The desktop picks the one that fits its panel.
const ICON_SIZES: [u32; 4] = [22, 24, 32, 64];

struct Tray {
    events: UnboundedSender<Event>,
    look: Look,
    shown: Arc<AtomicBool>,
}

/// What the tray shows.
#[derive(Clone, PartialEq)]
pub struct Look {
    pub mood: Mood,
    pub tooltip: String,
    pub items: Vec<Item>,
}

/// The running tray icon.
pub struct TrayIcon {
    handle: Option<Handle<Tray>>,
    /// Whether the desktop has a place for it at the moment.
    shown: Arc<AtomicBool>,
    look: Look,
}

impl TrayIcon {
    /// Adds the icon. If the desktop has no tray yet, it comes up as soon as there is one.
    pub async fn add(look: Look, events: UnboundedSender<Event>) -> Self {
        let shown = Arc::new(AtomicBool::new(true));
        let tray = Tray { events, look: look.clone(), shown: shown.clone() };
        // It only fails without D-Bus.
        let handle = tray.assume_sni_available(true).spawn().await.ok();
        TrayIcon { handle, shown, look }
    }

    pub fn is_shown(&self) -> bool {
        self.handle.is_some() && self.shown.load(Ordering::SeqCst)
    }

    pub async fn update(&mut self, look: Look) {
        if look == self.look {
            return;
        }
        self.look = look.clone();
        if let Some(handle) = &self.handle {
            handle.update(|tray| tray.look = look).await;
        }
    }

    pub async fn remove(self) {
        if let Some(handle) = self.handle {
            handle.shutdown().await;
        }
    }
}

impl Tray {
    fn send(&self, event: Event) {
        // The app is closing when nobody listens any more.
        let _ = self.events.send(event);
    }

    fn set_shown(&self, shown: bool) {
        self.shown.store(shown, Ordering::SeqCst);
        self.send(Event::Changed);
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "cml-companion".into()
    }

    fn title(&self) -> String {
        APP_NAME.into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        ICON_SIZES.map(|size| icon(size, self.look.mood)).into()
    }

    fn tool_tip(&self) -> ToolTip {
        let (title, description) = self.look.tooltip.split_once('\n').unwrap_or((APP_NAME, ""));
        ToolTip { title: title.into(), description: description.into(), ..Default::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32, token: Option<String>) {
        self.send(Event::Open(token));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        self.look.items.iter().map(menu_item).collect()
    }

    fn tray_available(&self) {
        self.set_shown(true);
    }

    fn tray_unavailable(&self, _reason: ksni::Error) -> bool {
        self.set_shown(false);
        true
    }
}

fn menu_item(item: &Item) -> MenuItem<Tray> {
    // In a menu text, one _ marks the next letter as a shortcut.
    let label = |text: &str| text.replace('_', "__");
    let choose = |action: Action| {
        Box::new(move |tray: &mut Tray, token| tray.send(Event::Do(action, Origin::Tray(token))))
            as Box<dyn Fn(&mut Tray, Option<String>) + Send>
    };
    match item {
        Item::Text(text) => StandardItem { label: label(text), enabled: false, ..Default::default() }.into(),
        Item::Separator => MenuItem::Separator,
        Item::Do(action, text) => {
            StandardItem { label: label(text), activate: choose(*action), ..Default::default() }.into()
        }
        Item::Switch(action, text, on) => {
            CheckmarkItem { label: label(text), checked: *on, activate: choose(*action), ..Default::default() }.into()
        }
    }
}

/// The icon as the desktop wants it: with the alpha value first.
fn icon(size: u32, mood: Mood) -> Icon {
    let mut data = draw_icon(size, mood.color());
    for pixel in data.chunks_exact_mut(4) {
        pixel.rotate_right(1);
    }
    Icon { width: size as i32, height: size as i32, data }
}

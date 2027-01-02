//! The files of the page. They are part of the app, so the page needs no other computer: it works without internet, and
//! nobody can change it on its way here. src/edge/page has them as they are; nothing is built or packed. The drawings in
//! src/edge/page/sokren have a licence of their own, the MPL 2.0.

/// What the page may do, for the browser to enforce: only files and data of this app, and no code in the page itself.
/// `blob:` is the logo from a kit that the member picked on their own PC (models.js).
pub const POLICY: &str = "content-security-policy: default-src 'none'; script-src 'self'; style-src 'self'; \
    font-src 'self'; img-src blob:; connect-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'none'\r\n";

pub struct File {
    pub kind: &'static str,
    pub bytes: &'static [u8],
}

const HTML: &str = "text/html; charset=utf-8";
const SCRIPT: &str = "text/javascript; charset=utf-8";
const STYLE: &str = "text/css; charset=utf-8";
const JSON: &str = "application/json";
const FONT: &str = "font/woff2";

macro_rules! files {
    ($($path:literal $kind:ident $file:literal)*) => {
        /// The file at an address. Only these can be asked for, whatever the address is.
        pub fn file(path: &str) -> Option<File> {
            match path {
                $($path => Some(File { kind: $kind, bytes: include_bytes!(concat!("page/", $file)) }),)*
                _ => None,
            }
        }

        #[cfg(all(test, feature = "mock"))]
        pub const PATHS: &[&str] = &[$($path),*];
    };
}

files! {
    "/" HTML "index.html"
    "/style.css" STYLE "style.css"
    "/font.woff2" FONT "font.woff2"
    "/ships.json" JSON "ships.json"
    "/app.js" SCRIPT "app.js"
    "/bodies.js" SCRIPT "bodies.js"
    "/buttons.js" SCRIPT "buttons.js"
    "/components.js" SCRIPT "components.js"
    "/controls.js" SCRIPT "controls.js"
    "/danger.js" SCRIPT "danger.js"
    "/dom.js" SCRIPT "dom.js"
    "/drawing.js" SCRIPT "drawing.js"
    "/drawn-ship.js" SCRIPT "drawn-ship.js"
    "/engineering.js" SCRIPT "engineering.js"
    "/figures.js" SCRIPT "figures.js"
    "/flight.js" SCRIPT "flight.js"
    "/frame.js" SCRIPT "frame.js"
    "/gl.js" SCRIPT "gl.js"
    "/hologram.js" SCRIPT "hologram.js"
    "/link.js" SCRIPT "link.js"
    "/map/drives.json" JSON "map/drives.json"
    "/map/guide.js" SCRIPT "map/guide.js"
    "/map/kept.js" SCRIPT "map/kept.js"
    "/map/look.js" SCRIPT "map/look.js"
    "/map/map.css" STYLE "map/map.css"
    "/map/map.js" SCRIPT "map/map.js"
    "/map/panel.js" SCRIPT "map/panel.js"
    "/map/places.js" SCRIPT "map/places.js"
    "/map/places.json" JSON "map/places.json"
    "/map/routes.js" SCRIPT "map/routes.js"
    "/map/sky.js" SCRIPT "map/sky.js"
    "/map/source.js" SCRIPT "map/source.js"
    "/map/travel.js" SCRIPT "map/travel.js"
    "/model.js" SCRIPT "model.js"
    "/model-worker.js" SCRIPT "model-worker.js"
    "/models.js" SCRIPT "models.js"
    "/my-ship.js" SCRIPT "my-ship.js"
    "/org.js" SCRIPT "org.js"
    "/pen.js" SCRIPT "pen.js"
    "/plain.js" SCRIPT "plain.js"
    "/readings.js" SCRIPT "readings.js"
    "/real-ship.js" SCRIPT "real-ship.js"
    "/room.js" SCRIPT "room.js"
    "/schematic.js" SCRIPT "schematic.js"
    "/ships.js" SCRIPT "ships.js"
    "/signals.js" SCRIPT "signals.js"
    "/sokren/holo-data.js" SCRIPT "sokren/holo-data.js"
    "/sokren/holo-mesh.js" SCRIPT "sokren/holo-mesh.js"
    "/spot.js" SCRIPT "spot.js"
    "/star-map.js" SCRIPT "star-map.js"
    "/systems.js" SCRIPT "systems.js"
    "/ui.js" SCRIPT "ui.js"
    "/where.js" SCRIPT "where.js"
    "/you.js" SCRIPT "you.js"
}

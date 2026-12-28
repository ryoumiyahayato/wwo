use super::{Action, Hit, Ink, Mesh};

/// Coordinates are in the same physical-window pixels as the overlay meshes and winit input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Drawer, Desk(crate::formal_ui::gameplay::Drawer), Event, Country, Selection, PlaceDetails,
    Transport, Dashboard, Page(crate::formal_ui::Page), International, Regional, MarketMap,
    Menu(crate::formal_ui::Menu), Messages, Search, Resources, Logistics, Staff,
    Legend(super::Mode), LogisticsLegend, BuildInfo, RendererInfo, Atlas,
}

#[derive(Clone, Copy)]
struct Capture { kind: Kind, grab: [f32; 2], dimensions: [f32; 2] }

#[derive(Default)]
pub(crate) struct Layout {
    origins: Vec<(Kind, [f32; 2])>,
    capture: Option<Capture>,
    pub(crate) pressed: Option<Kind>,
    hidden: Vec<Kind>,
    order: Vec<Kind>,
}

// Keep every surface, flag, glyph and hit together from composition to submission.
// Map markers and base HUD controls remain in their original buffers below the stack.
#[derive(Default)]
pub(crate) struct Stack(Vec<Window>);

struct Window {
    kind: Option<Kind>,
    layers: Vec<(Mesh, Ink)>,
    hits: Vec<Hit>,
}

impl Stack {
    pub fn capture(&mut self, layers: Vec<(Mesh, Ink)>, hits: &mut Vec<Hit>) {
        let marker = hits.iter().rposition(|h|matches!(h.action,Action::Floating(_)));
        if marker.is_none() && layers.iter().all(|(mesh,_)|mesh.indices.is_empty()) { return; }
        let controls = marker.map_or_else(Vec::new, |start|hits.split_off(start));
        let kind = controls.first().and_then(|hit|match hit.action {
            Action::Floating(kind)=>Some(kind),
            _=>None,
        });
        self.0.push(Window {kind,layers,hits:controls});
    }

    pub fn hits(&self) -> impl Iterator<Item=Hit> + '_ {
        self.0.iter().flat_map(|w|w.hits.iter().copied())
    }

    pub fn publish(mut self, layout:&mut Layout, layers:&mut Vec<(Mesh, Ink)>, hits:&mut Vec<Hit>) {
        layout.order.retain(|kind|self.0.iter().any(|w|w.kind==Some(*kind)));
        for kind in self.0.iter().filter_map(|w|w.kind) {
            if !layout.order.contains(&kind) {layout.order.push(kind);}
        }
        if layout.order.contains(&Kind::Event) {layout.raise(Kind::Event);}
        self.0.sort_by_key(|window|match window.kind {
            None=>0,
            Some(kind)=>1+layout.order.iter().position(|&k|k==kind).unwrap_or_default(),
        });
        for window in self.0 {
            if window.kind==Some(Kind::Event) {hits.clear();}
            layers.extend(window.layers);
            hits.extend(window.hits);
        }
    }
}

fn clamp(size: [u32; 2], dimensions: [f32; 2], origin: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|i| origin[i].clamp(0., (size[i] as f32 - dimensions[i]).max(0.)))
}

impl Layout {
    pub fn top(&self) -> Option<Kind> { self.order.last().copied() }
    pub fn raise(&mut self, kind:Kind) -> bool {
        if self.order.last()==Some(&kind) {return false;}
        self.order.retain(|&k|k!=kind);
        self.order.push(kind);
        true
    }
    pub fn hide(&mut self, kind:Kind) {
        if !self.hidden(kind) {self.hidden.push(kind);}
        if self.captured()==Some(kind) {self.release();}
        if self.pressed==Some(kind) {self.pressed=None;}
        self.order.retain(|&k|k!=kind);
    }
    pub fn hidden(&self, kind:Kind) -> bool {self.hidden.contains(&kind)}
    pub fn restore(&mut self, kind:Kind) {self.hidden.retain(|&k|k!=kind);}
    // Keep the grabbed title at its original width until release. A saved
    // position then takes precedence over automatic edge placement.
    pub(crate) fn placement_width(&self, kind:Kind, automatic:f32, manual:f32) -> f32 {
        if let Some(c)=self.capture.filter(|c|c.kind==kind) {return c.dimensions[0];}
        if self.origins.iter().any(|row|row.0==kind) {manual} else {automatic}
    }
    pub fn bounds(&self, kind: Kind, size: [u32; 2], [x,y,w,h]: [f32; 4]) -> [f32; 4] {
        use crate::formal_ui::gameplay::Drawer;
        let [sw,sh]=size.map(|n|n as f32);
        let left=(sw*0.5-w-40.).floor();
        // Keep clear of the command strip and the portrait. Only shorten a
        // diplomacy drawer if the title, column heading, eight ordinary rows
        // and footer still fit. Keep that height stable throughout a drag.
        let available=sh-96.-190.;
        let above_portrait=kind==Kind::Desk(Drawer::Diplomacy)
            && (12. ..154.).contains(&left) && 96.+h>=sh*0.5-40.
            && available>=66.+24.+8.*34.+51.;
        let h=if above_portrait {h.min(available)} else {h};
        // Leave the station card at the left and the search bar above the market map.
        // A user placement always wins, including after a window resize.
        let origin=self.origins.iter().find(|row|row.0==kind).map_or_else(||match kind {
            Kind::Desk(Drawer::Forces | Drawer::Diplomacy) => {
                let usual=((sw-w)*0.48).clamp(22.,332.);
                // Use the full drawer envelope so switching between the roster
                // and fleet details never shifts its title or tabs sideways.
                let bottom=96.+crate::formal_ui::gameplay::drawer_rect(size)[3];
                // Reserve the map centre only if the portrait and its
                // three actions still fit to the left of the drawer.
                let fits=left>=154. && bottom>=sh*0.5-40. && 96.<=sh*0.5+40.;
                [if fits || above_portrait {usual.min(left)} else {usual},96.]
            }
            Kind::Drawer | Kind::Desk(_) => [((size[0] as f32-w)*0.48).clamp(22.,332.),96.],
            Kind::PlaceDetails => [(size[0] as f32-w)*0.62,154.],
            Kind::MarketMap => [x,124.],
            Kind::Resources => [x+54.,y+27.],
            Kind::Transport => [x+82.,y+30.],
            _ => [x,y],
        },|row|row.1);
        let [l,t] = clamp(size, [w,h], origin);
        [l,t,w,h]
    }
    #[cfg(test)]
    pub fn begin(&mut self, kind: Kind, rect: [f32; 4], at: [f64; 2]) -> bool {
        self.begin_title(kind, rect, at, rect[2]-54., 34.)
    }
    pub fn begin_title(&mut self, kind: Kind, [x,y,w,h]: [f32; 4], at: [f64; 2],
        title_width: f32, title_height: f32) -> bool {
        let grab = [at[0] as f32 - x, at[1] as f32 - y];
        // Never steal clicks from the close button on the right, or from the rows below the title.
        if !(0. .. title_width.min(w)).contains(&grab[0]) || !(0. .. title_height.min(h)).contains(&grab[1]) { return false; }
        self.capture=Some(Capture { kind, grab, dimensions:[w,h] }); true
    }
    pub fn moving(&self) -> bool { self.capture.is_some() }
    pub fn captured(&self) -> Option<Kind> { self.capture.map(|capture|capture.kind) }
    pub fn motion(&mut self, size:[u32; 2], at:[f64; 2]) -> bool {
        let Some(c) = self.capture else { return false; };
        let origin=clamp(size, c.dimensions,[at[0] as f32 - c.grab[0], at[1] as f32 - c.grab[1]]);
        if let Some(row)=self.origins.iter_mut().find(|row|row.0==c.kind) { row.1=origin; }
        else { self.origins.push((c.kind,origin)); }
        true
    }
    pub fn release(&mut self) -> bool { self.capture.take().is_some() }
}

// Cached panels may outlive the world snapshot used to draw them.
pub(crate) fn shift(vertices: &mut [crate::compact::Vertex], [dx,dy]: [f32;2]) {
    if dx==0. && dy==0. {return;}
    for vertex in vertices {
        vertex.position[0]+=dx;
        vertex.position[1]+=dy;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floating_title_capture_preserves_grab_clamps_resize_and_keeps_other_panels_still() {
        let mut layout=Layout::default();
        let size=[1000,700];
        let rect=[22.,84.,416.,436.];
        assert!(!layout.begin(Kind::Drawer,rect,[411.,97.]));
        assert!(!layout.begin(Kind::Drawer,rect,[37.,140.]));
        assert!(layout.begin(Kind::Drawer,rect,[37.,94.]));
        assert!(layout.motion(size,[70.,80.]));
        assert_eq!(layout.bounds(Kind::Drawer,size,rect),[55.,70.,416.,436.]);
        assert!(layout.motion(size,[1200.,1100.]));
        assert_eq!(layout.bounds(Kind::Drawer,size,rect),[584.,264.,416.,436.]);
        assert_eq!(layout.bounds(Kind::Drawer,[640,480],rect),[224.,44.,416.,436.]);
        assert_eq!(layout.bounds(Kind::Selection,size,rect),rect);
        assert_eq!(layout.bounds(Kind::Country,size,rect),rect);
        assert!(layout.motion(size,[-100.,-50.]));
        assert_eq!(layout.bounds(Kind::Drawer,size,rect),[0.,0.,416.,436.]);
        assert!(layout.release());
        assert!(!layout.motion(size,[150.,150.]));
        assert!(!layout.release());
    }
}

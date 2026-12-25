// SPDX-License-Identifier: GPL-3.0-or-later
//! The window: the remote shown, switching between remotes, and the pages
//! that add one (kind of device, brand, trying codes, name).

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;
use libadwaita as adw;
use omaremote::find::{Finder, Next};
use omaremote::keys::{pretty, Key};
use omaremote::pack::{self, Model, Pack};
use omaremote::send::{self, Transmitter};
use omaremote::signal::Signal;
use omaremote::store::{key_map, Button, Remotes, Saved};
use omaremote::{flipper, keys};

use crate::script::Step;

pub const APP_ID: &str = "io.github.imdabossou.Omaremote";

/// Sizes are for a phone about 450 px wide; every button is at least 48 px
/// high. Colors are libadwaita's, so they follow the Omarchy theme.
const CSS: &str = "
.remote { padding: 0 16px 12px 16px; }
.remote button { min-height: 52px; font-size: 16px; }
.remote button image { -gtk-icon-size: 22px; }
.remote .dpad button { min-width: 84px; min-height: 76px; border-radius: 22px; }
.remote .dpad button.ok { font-size: 20px; font-weight: 700; }
.remote .digits button { min-height: 68px; font-size: 26px; }
.remote .rocker { background-color: var(--card-bg-color); border-radius: 26px; }
.remote .rocker button { min-height: 60px; font-size: 26px; border-radius: 26px; }
.remote .rocker label.what { font-size: 13px; opacity: 0.7; }
.remote button.power { min-width: 84px; min-height: 84px; border-radius: 999px; padding: 0; }
.remote button.power image { -gtk-icon-size: 34px; }
.finder button { min-height: 60px; font-size: 17px; }
.finder .code { font-feature-settings: \"tnum\"; opacity: 0.7; }
";

pub fn run(script: Option<Vec<Step>>) -> glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    let ui: Rc<RefCell<Option<Rc<Ui>>>> = Rc::default();
    let script = RefCell::new(script);
    app.connect_activate(move |app| {
        let current = ui.borrow().clone();
        let u = current.unwrap_or_else(|| {
            let u = Ui::build(app);
            *ui.borrow_mut() = Some(u.clone());
            u
        });
        u.window.present();
        u.check_transmitter();
        if let Some(steps) = script.take() {
            glib::spawn_future_local(u.clone().run_script(steps));
        }
    });
    app.run_with_args::<&str>(&[])
}

/// Trying a brand's codes.
struct Search {
    category: String,
    brand: String,
    models: Vec<Model>,
    finder: Finder,
    /// The code on offer, and the button it is for.
    signal: Option<Signal>,
    key: Key,
    /// The power code that worked, to switch the device back on.
    power: Option<Signal>,
    /// Buttons that worked so far.
    worked: usize,
}

impl Search {
    fn new(category: &str, brand: &str, models: Vec<Model>) -> Search {
        Search {
            category: category.into(),
            brand: brand.into(),
            finder: Finder::new(models.iter().map(|m| m.buttons.as_slice())),
            models,
            signal: None,
            key: Key::Power,
            power: None,
            worked: 0,
        }
    }

    fn restart(&mut self) {
        self.finder = Finder::new(self.models.iter().map(|m| m.buttons.as_slice()));
        self.power = None;
        self.worked = 0;
    }

    fn next(&mut self) -> Next {
        let slices: Vec<&[Button]> = self.models.iter().map(|m| m.buttons.as_slice()).collect();
        self.finder.next(&slices)
    }
}

/// The widgets of the page that tries codes.
struct SearchPage {
    title: gtk::Label,
    hint: gtk::Label,
    code: gtk::Label,
    send: gtk::Button,
    no: gtk::Button,
    yes: gtk::Button,
    power: gtk::Button,
}

/// What a button of the search page does.
type Handler = Box<dyn Fn(&Rc<Ui>)>;

struct Ui {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    toast: RefCell<Option<adw::Toast>>,
    nav: adw::NavigationView,
    banner: adw::Banner,
    title: gtk::Label,
    title_button: gtk::MenuButton,
    body: adw::Bin,
    panes: RefCell<Option<adw::ViewStack>>,
    remotes: RefCell<Remotes>,
    path: PathBuf,
    /// The saved remotes couldn't be read: nothing is written over them.
    unreadable: Cell<bool>,
    pack: Option<Pack>,
    transmitter: Transmitter,
    _theme: Option<gio::FileMonitor>,
}

impl Ui {
    fn build(app: &adw::Application) -> Rc<Ui> {
        let theme = omatel_theme::install(CSS);
        let (failed_tx, failed_rx) = async_channel::unbounded();
        let transmitter = Transmitter::start(move |e| {
            let _ = failed_tx.send_blocking(e);
        });
        let path = Remotes::default_path();
        let (remotes, unreadable) = match Remotes::load(&path) {
            Ok(r) => (r, false),
            Err(e) => {
                tracing::error!(error = %format!("{e:#}"), "saved remotes");
                (Remotes::default(), true)
            }
        };
        let pack = pack::builtin()
            .map_err(|e| tracing::error!(error = %format!("{e:#}"), "code pack"))
            .ok();

        let title = gtk::Label::builder()
            .css_classes(["title"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let title_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        title_box.append(&title);
        title_box.append(&gtk::Image::from_icon_name("pan-down-symbolic"));
        let ui = Rc::new(Ui {
            window: adw::ApplicationWindow::builder()
                .application(app)
                .title("Remote")
                .default_width(450)
                .default_height(920)
                .build(),
            toasts: adw::ToastOverlay::new(),
            toast: RefCell::new(None),
            nav: adw::NavigationView::new(),
            banner: adw::Banner::new(""),
            title,
            title_button: gtk::MenuButton::builder()
                .child(&title_box)
                .css_classes(["flat"])
                .tooltip_text("Switch remote")
                .build(),
            body: adw::Bin::new(),
            panes: RefCell::new(None),
            remotes: RefCell::new(remotes),
            path,
            unreadable: Cell::new(unreadable),
            pack,
            transmitter,
            _theme: theme,
        });
        ui.assemble(app);
        ui.show_remote();
        if unreadable {
            ui.toast("Your saved remotes can't be read. Nothing will be changed.");
        }
        let weak = Rc::downgrade(&ui);
        glib::spawn_future_local(async move {
            while let Ok(e) = failed_rx.recv().await {
                let Some(ui) = weak.upgrade() else { break };
                ui.toast(&format!("Not sent: {e}"));
                ui.check_transmitter();
            }
        });
        ui
    }

    fn assemble(self: &Rc<Self>, app: &adw::Application) {
        let menu = gio::Menu::new();
        let this = gio::Menu::new();
        this.append(Some("Rename…"), Some("app.rename"));
        this.append(Some("Remove…"), Some("app.remove"));
        menu.append_section(None, &this);
        let more = gio::Menu::new();
        more.append(Some("Import a remote file…"), Some("app.import"));
        more.append(Some("About Remote"), Some("app.about"));
        menu.append_section(None, &more);

        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&self.title_button));
        let add = gtk::Button::from_icon_name("list-add-symbolic");
        add.set_tooltip_text(Some("Add a remote"));
        let ui = Rc::downgrade(self);
        add.connect_clicked(move |_| {
            if let Some(ui) = ui.upgrade() {
                ui.push_kinds();
            }
        });
        header.pack_start(&add);
        header.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .tooltip_text("Menu")
                .menu_model(&menu)
                .build(),
        );
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.add_top_bar(&self.banner);
        toolbar.set_content(Some(&self.body));
        let root = adw::NavigationPage::new(&toolbar, "Remote");
        root.set_tag(Some("root"));
        self.nav.add(&root);
        self.toasts.set_child(Some(&self.nav));
        self.window.set_content(Some(&self.toasts));

        self.action(app, "rename", Self::ask_rename);
        self.action(app, "remove", Self::ask_remove);
        self.action(app, "import", Self::ask_import);
        self.action(app, "about", Self::about);
    }

    fn action(self: &Rc<Self>, app: &adw::Application, name: &str, run: fn(&Rc<Ui>)) {
        let action = gio::SimpleAction::new(name, None);
        let ui = Rc::downgrade(self);
        action.connect_activate(move |_, _| {
            if let Some(ui) = ui.upgrade() {
                run(&ui);
            }
        });
        app.add_action(&action);
    }

    fn set_action(&self, name: &str, on: bool) {
        let action = self
            .window
            .application()
            .and_then(|a| a.lookup_action(name));
        if let Some(a) = action.and_downcast::<gio::SimpleAction>() {
            a.set_enabled(on);
        }
    }

    fn toast(&self, text: &str) {
        // One at a time: a held button could queue dozens.
        let toast = adw::Toast::builder()
            .title(glib::markup_escape_text(text))
            .timeout(4)
            .build();
        let old = self.toast.replace(Some(toast.clone()));
        if let Some(old) = old {
            old.dismiss();
        }
        self.toasts.add_toast(toast);
    }

    fn check_transmitter(&self) {
        match send::find() {
            Ok(_) => self.banner.set_revealed(false),
            Err(e) => {
                self.banner.set_title(&e.to_string());
                self.banner.set_revealed(true);
            }
        }
    }

    // ---- The remote ----

    /// Builds the page for the current remote, and the list of the others.
    fn show_remote(self: &Rc<Self>) {
        let remotes = self.remotes.borrow();
        let current = remotes.current();
        self.panes.take();
        self.set_action("rename", current.is_some());
        self.set_action("remove", current.is_some());
        self.title_button.set_sensitive(current.is_some());
        let Some(remote) = current else {
            self.title.set_label("Remote");
            let add = gtk::Button::builder()
                .label("Add a remote")
                .css_classes(["pill", "suggested-action"])
                .halign(gtk::Align::Center)
                .build();
            let ui = Rc::downgrade(self);
            add.connect_clicked(move |_| {
                if let Some(ui) = ui.upgrade() {
                    ui.push_kinds();
                }
            });
            self.body.set_child(Some(
                &adw::StatusPage::builder()
                    .icon_name("video-display-symbolic")
                    .title("No remotes yet")
                    .description("Control a TV, soundbar, fan or lights with your phone.")
                    .child(&add)
                    .build(),
            ));
            return;
        };
        self.title.set_label(&remote.name);
        self.title_button
            .set_popover(Some(&self.switcher(&remotes, remote.id)));
        let keys = key_map(&remote.buttons);
        let pad = [Key::Up, Key::Down, Key::Left, Key::Right, Key::Ok];
        let has_pad = pad.iter().filter(|k| keys.contains_key(k)).count() >= 4;
        let tuner = keys.contains_key(&Key::ChUp) && keys.contains_key(&Key::VolUp);
        if has_pad || tuner {
            self.body.set_child(Some(&self.full_remote(remote)));
        } else {
            self.body.set_child(Some(&self.plain_remote(remote)));
        }
    }

    fn switcher(self: &Rc<Self>, remotes: &Remotes, current: u64) -> gtk::Popover {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        let popover = gtk::Popover::new();
        for r in &remotes.remotes {
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&r.name))
                .activatable(true)
                .build();
            row.add_suffix(
                &gtk::Image::builder()
                    .icon_name("object-select-symbolic")
                    .opacity(if r.id == current { 1.0 } else { 0.0 })
                    .build(),
            );
            let (ui, id, p) = (Rc::downgrade(self), r.id, popover.downgrade());
            row.connect_activated(move |_| {
                if let Some(p) = p.upgrade() {
                    p.popdown();
                }
                let ui = ui.clone();
                // The popover this row is in goes away with the page.
                glib::idle_add_local_once(move || {
                    if let Some(ui) = ui.upgrade() {
                        ui.remotes.borrow_mut().last = Some(id);
                        ui.save();
                        ui.show_remote();
                    }
                });
            });
            list.append(&row);
        }
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(480)
            .width_request(300)
            .build();
        popover.set_child(Some(&scroll));
        popover
    }

    /// Makes `button` send `signal` while it is down, like a button of a
    /// real remote.
    fn wire(&self, button: &gtk::Button, signal: Signal) {
        let down = Rc::new(Cell::new(false));
        let handled = Rc::new(Cell::new(false));
        let (t, s) = (self.transmitter.clone(), signal.clone());
        let (d, h) = (down.clone(), handled.clone());
        button.connect_state_flags_changed(move |b, _| {
            let active = b.state_flags().contains(gtk::StateFlags::ACTIVE);
            if active == d.get() {
                return;
            }
            d.set(active);
            if active {
                h.set(true);
                buzz();
                t.down(&s);
            } else {
                t.up();
                let h = h.clone();
                glib::idle_add_local_once(move || h.set(false));
            }
        });
        // Leaving the page with a finger on it is letting go.
        let (t, d, h) = (self.transmitter.clone(), down, handled.clone());
        button.connect_unmap(move |_| {
            h.set(false);
            if d.replace(false) {
                t.up();
            }
        });
        // A keyboard or a screen reader clicks without pressing.
        let t = self.transmitter.clone();
        button.connect_clicked(move |_| {
            if !handled.get() {
                buzz();
                t.tap(&signal);
            }
        });
    }

    /// A button with a fixed place. What the remote doesn't have stays
    /// there, switched off, so nothing moves between remotes.
    fn key_button(&self, remote: &Saved, key: Key, icon: Option<&str>, text: &str) -> gtk::Button {
        let button = gtk::Button::builder()
            .tooltip_text(key.label())
            .hexpand(true)
            .build();
        match icon {
            Some(i) => button.set_icon_name(i),
            None => button.set_label(text),
        }
        match key_map(&remote.buttons).get(&key) {
            Some(&i) => self.wire(&button, remote.buttons[i].signal.clone()),
            None => button.set_sensitive(false),
        }
        button
    }

    /// For a TV and everything with a menu: arrows, numbers and the rest
    /// take turns in the upper half; volume, power and channels stay put
    /// under the thumb.
    fn full_remote(self: &Rc<Self>, remote: &Saved) -> gtk::Box {
        let key = |k: Key, icon: Option<&str>, text: &str| self.key_button(remote, k, icon, text);
        let row = |buttons: [gtk::Button; 3]| {
            let b = gtk::Box::builder().spacing(10).homogeneous(true).build();
            buttons.iter().for_each(|w| b.append(w));
            b
        };

        let dpad = gtk::Grid::builder()
            .css_classes(["dpad"])
            .halign(gtk::Align::Center)
            .row_spacing(8)
            .column_spacing(8)
            .build();
        let ok = key(Key::Ok, None, "OK");
        ok.add_css_class("ok");
        dpad.attach(&key(Key::Up, Some("go-up-symbolic"), ""), 1, 0, 1, 1);
        dpad.attach(
            &key(Key::Left, Some("go-previous-symbolic"), ""),
            0,
            1,
            1,
            1,
        );
        dpad.attach(&ok, 1, 1, 1, 1);
        dpad.attach(&key(Key::Right, Some("go-next-symbolic"), ""), 2, 1, 1, 1);
        dpad.attach(&key(Key::Down, Some("go-down-symbolic"), ""), 1, 2, 1, 1);
        let control = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .valign(gtk::Align::End)
            .build();
        control.append(&row([
            key(Key::Source, None, "Input"),
            key(Key::Menu, None, "Menu"),
            key(Key::Info, None, "Info"),
        ]));
        control.append(&dpad);

        let digits = gtk::Grid::builder()
            .css_classes(["digits"])
            .valign(gtk::Align::End)
            .row_spacing(8)
            .column_spacing(10)
            .column_homogeneous(true)
            .build();
        for d in 0..10u8 {
            let (x, y) = if d == 0 {
                (1, 3)
            } else {
                ((d - 1) % 3, (d - 1) / 3)
            };
            let b = key(Key::Digit(d), None, &d.to_string());
            digits.attach(&b, x.into(), y.into(), 1, 1);
        }

        let placed = key_map(&remote.buttons);
        let rest: Vec<&Button> = remote
            .buttons
            .iter()
            .enumerate()
            .filter(|(i, _)| !placed.values().any(|p| p == i))
            .map(|(_, b)| b)
            .collect();

        let panes = adw::ViewStack::builder().vexpand(true).build();
        panes.add_titled_with_icon(
            &control,
            Some("control"),
            "Control",
            "input-touchpad-symbolic",
        );
        panes.add_titled_with_icon(
            &digits,
            Some("numbers"),
            "Numbers",
            "input-dialpad-symbolic",
        );
        let more: gtk::Widget = if rest.is_empty() {
            adw::StatusPage::builder()
                .title("No other buttons")
                .build()
                .upcast()
        } else {
            self.button_list(&rest).upcast()
        };
        panes.add_titled_with_icon(&more, Some("more"), "More", "view-more-symbolic");

        let rocker = |up: Key, down: Key, what: &str, signs: [&str; 2]| {
            let b = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .css_classes(["rocker"])
                .hexpand(true)
                .build();
            let label = gtk::Label::builder()
                .label(what)
                .css_classes(["what"])
                .build();
            for (i, k) in [up, down].into_iter().enumerate() {
                let w = key(k, None, signs[i]);
                w.add_css_class("flat");
                if i == 1 {
                    b.append(&label);
                }
                b.append(&w);
            }
            b
        };
        let power = key(Key::Power, Some("system-shutdown-symbolic"), "");
        power.add_css_class("power");
        power.set_hexpand(false);
        power.set_halign(gtk::Align::Center);
        power.set_valign(gtk::Align::Center);
        let thumb = gtk::Box::builder().spacing(10).homogeneous(true).build();
        thumb.append(&rocker(Key::VolUp, Key::VolDown, "Volume", ["+", "−"]));
        thumb.append(&power);
        thumb.append(&rocker(Key::ChUp, Key::ChDown, "Channel", ["+", "−"]));

        let inner = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["remote"])
            .spacing(14)
            .vexpand(true)
            .build();
        inner.append(&panes);
        inner.append(&row([
            key(Key::Back, None, "Back"),
            key(Key::Home, Some("go-home-symbolic"), ""),
            key(Key::Mute, Some("audio-volume-muted-symbolic"), ""),
        ]));
        inner.append(&thumb);
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page.append(&inner);
        page.append(
            &adw::ViewSwitcherBar::builder()
                .stack(&panes)
                .reveal(true)
                .build(),
        );
        *self.panes.borrow_mut() = Some(panes);
        page
    }

    /// Lights, fans and the like: all their buttons, from the bottom up.
    fn plain_remote(self: &Rc<Self>, remote: &Saved) -> gtk::Box {
        let all: Vec<&Button> = remote.buttons.iter().collect();
        let page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["remote"])
            .build();
        page.append(&self.button_list(&all));
        page
    }

    fn button_list(&self, buttons: &[&Button]) -> gtk::ScrolledWindow {
        let flow = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .homogeneous(true)
            .min_children_per_line(3)
            .max_children_per_line(3)
            .row_spacing(8)
            .column_spacing(8)
            .valign(gtk::Align::End)
            .build();
        for b in buttons {
            let label = gtk::Label::builder()
                .label(pretty(&b.name))
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .lines(2)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .justify(gtk::Justification::Center)
                .max_width_chars(10)
                .build();
            let w = gtk::Button::builder()
                .child(&label)
                .tooltip_text(pretty(&b.name))
                .build();
            // A list scrolls: its buttons send on a tap, not on a touch
            // that turns into a scroll.
            let (t, s) = (self.transmitter.clone(), b.signal.clone());
            w.connect_clicked(move |_| {
                buzz();
                t.tap(&s);
            });
            flow.insert(&w, -1);
            if let Some(child) = w.parent() {
                child.set_focusable(false);
            }
        }
        gtk::ScrolledWindow::builder()
            .child(&flow)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build()
    }

    fn save(&self) {
        if self.unreadable.get() {
            self.toast("Not saved: your saved remotes can't be read.");
            return;
        }
        if let Err(e) = self.remotes.borrow().save(&self.path) {
            tracing::error!(error = %format!("{e:#}"), "saving");
            self.toast(&format!("Not saved: {e}"));
        }
    }

    // ---- Adding a remote ----

    fn push(&self, title: &str, content: &impl IsA<gtk::Widget>, bottom: Option<&gtk::Widget>) {
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(content));
        if let Some(b) = bottom {
            toolbar.add_bottom_bar(b);
        }
        self.nav.push(&adw::NavigationPage::new(&toolbar, title));
    }

    fn push_kinds(self: &Rc<Self>) {
        let Some(pack) = &self.pack else {
            self.toast("The codes can't be read. Install Remote again.");
            return;
        };
        let list = list_box();
        for (kind, brands) in pack.categories() {
            let row = nav_row(kind, &count(brands, "brand"));
            let (ui, kind) = (Rc::downgrade(self), kind.to_string());
            row.connect_activated(move |_| {
                if let Some(ui) = ui.upgrade() {
                    ui.push_brands(&kind);
                }
            });
            list.append(&row);
        }
        self.push("What is it?", &scrolled(&list), None);
    }

    fn push_brands(self: &Rc<Self>, kind: &str) {
        let Some(pack) = &self.pack else { return };
        let list = list_box();
        for brand in pack.brands(kind) {
            let row = nav_row(&brand.name, &count(brand.models, "remote"));
            let (ui, brand) = (Rc::downgrade(self), brand.clone());
            row.connect_activated(move |_| {
                let Some(ui) = ui.upgrade() else { return };
                match ui.pack.as_ref().map(|p| p.models(&brand)) {
                    Some(Ok(models)) => ui.push_search(&brand.category, &brand.name, models),
                    _ => ui.toast("These codes can't be read."),
                }
            });
            list.append(&row);
        }
        list.set_placeholder(Some(
            &gtk::Label::builder()
                .label("No such brand")
                .css_classes(["dim-label"])
                .margin_top(24)
                .margin_bottom(24)
                .build(),
        ));
        // At the bottom, above the keyboard, where the thumb is.
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search brands")
            .margin_start(12)
            .margin_end(12)
            .margin_top(8)
            .margin_bottom(8)
            .height_request(48)
            .build();
        let entry = search.clone();
        list.set_filter_func(move |row| {
            let wanted = entry.text().to_lowercase();
            row.downcast_ref::<adw::ActionRow>()
                .is_none_or(|r| r.title().to_lowercase().contains(wanted.trim()))
        });
        let l = list.downgrade();
        search.connect_search_changed(move |_| {
            if let Some(l) = l.upgrade() {
                l.invalidate_filter();
            }
        });
        self.push("Which brand?", &scrolled(&list), Some(search.upcast_ref()));
    }

    fn push_search(self: &Rc<Self>, kind: &str, brand: &str, models: Vec<Model>) {
        let mut search = Search::new(kind, brand, models);
        if search.next() == Next::NotFound {
            // Nothing to try: none has a button everybody would notice.
            self.push_models(&search);
            return;
        }
        let label = |class: &str| {
            gtk::Label::builder()
                .css_classes([class])
                .wrap(true)
                .justify(gtk::Justification::Center)
                .build()
        };
        let button = |text: &str, class: &[&str]| {
            gtk::Button::builder()
                .label(text)
                .css_classes(class.to_vec())
                .hexpand(true)
                .build()
        };
        let page = Rc::new(SearchPage {
            title: label("title-1"),
            hint: label("body"),
            code: label("code"),
            send: button("", &["suggested-action"]),
            no: button("No, next code", &[]),
            yes: button("Yes, it worked", &[]),
            power: button("Power again", &["flat"]),
        });
        let search = Rc::new(RefCell::new(search));

        let top = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(14)
            .valign(gtk::Align::Center)
            .vexpand(true)
            .margin_start(24)
            .margin_end(24)
            .build();
        top.append(
            &gtk::Image::builder()
                .icon_name("network-wireless-symbolic")
                .pixel_size(72)
                .css_classes(["dim-label"])
                .build(),
        );
        top.append(&page.title);
        top.append(&page.hint);
        top.append(&page.code);
        // The buttons keep their places from the first code to the last.
        let answers = gtk::Box::builder().spacing(10).homogeneous(true).build();
        answers.append(&page.no);
        answers.append(&page.yes);
        let bottom = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["finder"])
            .spacing(10)
            .margin_start(16)
            .margin_end(16)
            .margin_top(8)
            .margin_bottom(16)
            .build();
        let by_model = button("Choose by model", &["flat"]);
        let extras = gtk::Box::builder().spacing(10).homogeneous(true).build();
        extras.append(&by_model);
        extras.append(&page.power);
        bottom.append(&extras);
        bottom.append(&page.send);
        bottom.append(&answers);

        self.offer(&search, &page);
        let on = |b: &gtk::Button, run: Handler| {
            let ui = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(ui) = ui.upgrade() {
                    run(&ui);
                }
            });
        };
        let (s, p) = (search.clone(), Rc::downgrade(&page));
        on(
            &page.send,
            Box::new(move |ui| {
                if let Some(p) = p.upgrade() {
                    ui.send_offer(&s, &p);
                }
            }),
        );
        let s = search.clone();
        on(
            &page.power,
            Box::new(move |ui| {
                if let Some(signal) = &s.borrow().power {
                    buzz();
                    ui.transmitter.tap(signal);
                }
            }),
        );
        let s = search.clone();
        on(&by_model, Box::new(move |ui| ui.push_models(&s.borrow())));
        let (s, p) = (search.clone(), Rc::downgrade(&page));
        on(
            &page.no,
            Box::new(move |ui| {
                let Some(p) = p.upgrade() else { return };
                s.borrow_mut().finder.did_nothing();
                // The next code goes out with the same tap.
                if ui.offer(&s, &p) {
                    ui.send_offer(&s, &p);
                }
            }),
        );
        let (s, p) = (search, Rc::downgrade(&page));
        on(
            &page.yes,
            Box::new(move |ui| {
                let Some(p) = p.upgrade() else { return };
                {
                    let mut s = s.borrow_mut();
                    if s.key == Key::Power {
                        s.power = s.signal.clone();
                    }
                    s.worked += 1;
                    s.finder.worked();
                }
                ui.offer(&s, &p);
            }),
        );
        // The page's content keeps these; its buttons only borrow them, or
        // they would keep each other for ever.
        top.connect_unrealize(move |_| {
            let _ = &page;
        });
        self.push(brand, &top, Some(bottom.upcast_ref()));
    }

    /// Shows the next question. True when there is another code of the
    /// same button to send.
    fn offer(self: &Rc<Self>, search: &Rc<RefCell<Search>>, page: &SearchPage) -> bool {
        let next = search.borrow_mut().next();
        page.no.set_sensitive(false);
        page.yes.set_sensitive(false);
        match next {
            Next::Try { key, signal, n, of } => {
                let mut s = search.borrow_mut();
                s.signal = Some(signal);
                s.key = key;
                let first = s.power.is_none();
                page.title.set_label(&key.label());
                page.hint.set_label(match (s.worked, first) {
                    (0, _) => "Point the top of the phone at the device, send the code and watch what it does.",
                    (1, false) => "Now to find the exact remote. If the device went off, tap Power again first.",
                    _ => "Another one, to find the exact remote.",
                });
                page.code.set_label(&format!("Code {n} of {of}"));
                page.send
                    .set_label(&format!("Send {}", lower_first(&key.label())));
                page.power.set_opacity(if first { 0.0 } else { 1.0 });
                page.power.set_sensitive(!first);
                n > 1
            }
            Next::Found(i) => {
                let s = search.borrow();
                let m = &s.models[i];
                self.push_name(&s.category, &s.brand, &m.name, m.buttons.clone());
                drop(s);
                // Coming back from there starts over. A new search never
                // begins with Found.
                search.borrow_mut().restart();
                self.offer(search, page);
                false
            }
            Next::NotFound => {
                search.borrow_mut().signal = None;
                page.title.set_label("No code worked");
                page.hint.set_label(
                    "Try again closer to the device, or choose the remote by its model. \
                     A recorded remote (.ir) can be imported from the menu.",
                );
                page.code.set_label("");
                page.send.set_label("Start again");
                page.power.set_opacity(0.0);
                page.power.set_sensitive(false);
                false
            }
        }
    }

    fn send_offer(self: &Rc<Self>, search: &Rc<RefCell<Search>>, page: &SearchPage) {
        let signal = search.borrow().signal.clone();
        match signal {
            Some(signal) => {
                buzz();
                self.transmitter.tap(&signal);
                page.no.set_sensitive(true);
                page.yes.set_sensitive(true);
            }
            None => {
                search.borrow_mut().restart();
                self.offer(search, page);
            }
        }
    }

    fn push_models(self: &Rc<Self>, search: &Search) {
        let list = list_box();
        for m in &search.models {
            let row = nav_row(&m.name, &count(m.buttons.len(), "button"));
            let (ui, kind, brand) = (
                Rc::downgrade(self),
                search.category.clone(),
                search.brand.clone(),
            );
            let m = m.clone();
            row.connect_activated(move |_| {
                if let Some(ui) = ui.upgrade() {
                    ui.push_name(&kind, &brand, &m.name, m.buttons.clone());
                }
            });
            list.append(&row);
        }
        self.push("Which model?", &scrolled(&list), None);
    }

    fn push_name(self: &Rc<Self>, kind: &str, brand: &str, model: &str, buttons: Vec<Button>) {
        let list = list_box();
        let name = adw::EntryRow::builder().title("Name").build();
        let default = match (brand, kind) {
            ("", _) => model.to_string(),
            (b, k) => format!("{b} {k}"),
        };
        name.set_text(&default);
        list.append(&name);
        for (title, value) in [
            ("Codes", [brand, model].join(" ").trim().to_string()),
            ("Buttons", buttons.len().to_string()),
        ] {
            let row = adw::ActionRow::builder()
                .title(title)
                .subtitle(glib::markup_escape_text(&value))
                .css_classes(["property"])
                .build();
            list.append(&row);
        }
        let test = gtk::Button::builder()
            .label("Try power")
            .hexpand(true)
            .build();
        match key_map(&buttons).get(&Key::Power) {
            Some(&i) => self.wire(&test, buttons[i].signal.clone()),
            None => test.set_sensitive(false),
        }
        let save = gtk::Button::builder()
            .label("Save")
            .css_classes(["suggested-action"])
            .hexpand(true)
            .build();
        let bottom = gtk::Box::builder()
            .css_classes(["finder"])
            .spacing(10)
            .homogeneous(true)
            .margin_start(16)
            .margin_end(16)
            .margin_top(8)
            .margin_bottom(16)
            .build();
        bottom.append(&test);
        bottom.append(&save);
        let remote = Saved {
            id: 0,
            name: String::new(),
            category: kind.into(),
            brand: brand.into(),
            model: model.into(),
            buttons,
        };
        let ui = Rc::downgrade(self);
        let entry = name.clone();
        save.connect_clicked(move |_| {
            let Some(ui) = ui.upgrade() else { return };
            let typed = entry.text().trim().to_string();
            let name = if typed.is_empty() {
                default.clone()
            } else {
                typed
            };
            ui.remotes.borrow_mut().add(Saved {
                name,
                ..remote.clone()
            });
            ui.save();
            ui.show_remote();
            ui.nav.pop_to_tag("root");
        });
        self.push("Name it", &scrolled(&list), Some(bottom.upcast_ref()));
        // The name is fine as it is: no keyboard until it is tapped.
        save.grab_focus();
    }

    // ---- The menu ----

    fn current(&self) -> Option<(u64, String)> {
        self.remotes
            .borrow()
            .current()
            .map(|r| (r.id, r.name.clone()))
    }

    fn ask_rename(self: &Rc<Self>) {
        let Some((id, name)) = self.current() else {
            return;
        };
        let entry = gtk::Entry::builder()
            .text(&name)
            .activates_default(true)
            .build();
        let dialog = adw::AlertDialog::builder()
            .heading("Rename")
            .extra_child(&entry)
            .close_response("cancel")
            .default_response("rename")
            .build();
        dialog.add_responses(&[("cancel", "Cancel"), ("rename", "Rename")]);
        dialog.set_response_appearance("rename", adw::ResponseAppearance::Suggested);
        let ui = Rc::downgrade(self);
        dialog.connect_response(Some("rename"), move |_, _| {
            let Some(ui) = ui.upgrade() else { return };
            let name = entry.text().trim().to_string();
            if !name.is_empty() {
                ui.remotes.borrow_mut().rename(id, &name);
                ui.save();
                ui.show_remote();
            }
        });
        dialog.present(Some(&self.window));
    }

    fn ask_remove(self: &Rc<Self>) {
        let Some((id, name)) = self.current() else {
            return;
        };
        let dialog = adw::AlertDialog::builder()
            .heading("Remove this remote?")
            .body(format!(
                "“{name}” will be gone. You can add it again from its brand."
            ))
            .close_response("cancel")
            .default_response("cancel")
            .build();
        dialog.add_responses(&[("cancel", "Cancel"), ("remove", "Remove")]);
        dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        let ui = Rc::downgrade(self);
        dialog.connect_response(Some("remove"), move |_, _| {
            if let Some(ui) = ui.upgrade() {
                ui.remotes.borrow_mut().remove(id);
                ui.save();
                ui.show_remote();
            }
        });
        dialog.present(Some(&self.window));
    }

    fn ask_import(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Recorded remotes (.ir)"));
        filter.add_suffix("ir");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title("Import a remote")
            .filters(&filters)
            .build();
        let ui = self.clone();
        glib::spawn_future_local(async move {
            // An error here is the chooser being closed.
            let Ok(file) = dialog.open_future(Some(&ui.window)).await else {
                return;
            };
            if let Some(path) = file.path() {
                ui.import(&path);
            }
        });
    }

    fn import(self: &Rc<Self>, path: &Path) {
        let small = std::fs::metadata(path).is_ok_and(|m| m.len() <= flipper::MAX_FILE as u64);
        let text = match small.then(|| std::fs::read(path)) {
            Some(Ok(t)) => t,
            _ => return self.toast("This file can't be read."),
        };
        let buttons = flipper::parse(&String::from_utf8_lossy(&text));
        if buttons.is_empty() {
            return self.toast("No remote in this file that can be sent.");
        }
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        self.push_name("", "", &keys::pretty(&stem), buttons);
    }

    fn about(self: &Rc<Self>) {
        let dialog = adw::AboutDialog::builder()
            .application_name("Remote")
            .application_icon(APP_ID)
            .version(env!("CARGO_PKG_VERSION"))
            .developer_name("Imdabossou")
            .website(env!("CARGO_PKG_REPOSITORY"))
            .issue_url(concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"))
            .license_type(gtk::License::Gpl30)
            .build();
        dialog.add_credit_section(
            Some("Codes"),
            &["Flipper-IRDB contributors https://github.com/Lucaslhm/Flipper-IRDB"],
        );
        if let Some(pack) = &self.pack {
            dialog.set_comments(&format!("Codes: {}", pack.source()));
        }
        dialog.present(Some(&self.window));
    }

    // ---- The test script ----

    async fn run_script(self: Rc<Self>, steps: Vec<Step>) {
        for step in steps {
            let page = || self.nav.visible_page().map(|p| p.upcast::<gtk::Widget>());
            let ok = match &step {
                Step::Wait(t) => {
                    glib::timeout_future(*t).await;
                    true
                }
                Step::Add => {
                    self.push_kinds();
                    true
                }
                Step::Pick(text) => page()
                    .and_then(|p| {
                        find_widget(&p, &|w| {
                            w.downcast_ref::<adw::ActionRow>()
                                .is_some_and(|r| r.is_mapped() && r.title() == *text)
                        })
                    })
                    .map(|w| w.emit_by_name::<()>("activated", &[]))
                    .is_some(),
                Step::Click(text) => page()
                    .and_then(|p| find_button(&p, text))
                    .map(|b| b.emit_clicked())
                    .is_some(),
                Step::Hold(t, text) => match page().and_then(|p| find_button(&p, text)) {
                    Some(b) => {
                        b.set_state_flags(gtk::StateFlags::ACTIVE, false);
                        glib::timeout_future(*t).await;
                        b.unset_state_flags(gtk::StateFlags::ACTIVE);
                        true
                    }
                    None => false,
                },
                Step::Pane(name) => self
                    .panes
                    .borrow()
                    .as_ref()
                    .map(|p| p.set_visible_child_name(name))
                    .is_some(),
                Step::Type(text) => page()
                    .and_then(|p| find_widget(&p, &|w| w.is_mapped() && w.is::<gtk::Text>()))
                    .and_downcast::<gtk::Text>()
                    .map(|t| t.set_text(text))
                    .is_some(),
                Step::Back => self.nav.pop(),
                Step::Shot(path) => match self.shot_after_paint(path).await {
                    Ok(()) => true,
                    Err(e) => {
                        eprintln!("omaremote: --script: {e}");
                        false
                    }
                },
                Step::Quit => {
                    self.window.close();
                    true
                }
            };
            if !ok {
                eprintln!("omaremote: --script: {step:?} failed");
            }
        }
    }

    /// The window's contents are only sure to be there right after it is
    /// painted.
    async fn shot_after_paint(self: &Rc<Self>, path: &Path) -> anyhow::Result<()> {
        let Some(clock) = self.window.frame_clock() else {
            return self.render_png(path);
        };
        self.window.queue_draw();
        let (tx, rx) = async_channel::bounded(1);
        let (ui, p) = (Rc::downgrade(self), path.to_path_buf());
        let t = tx.clone();
        let id = clock.connect_after_paint(move |_| {
            if let Some(ui) = ui.upgrade() {
                let _ = t.try_send(ui.render_png(&p));
            }
        });
        glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || {
            let _ = tx.try_send(Err(anyhow::anyhow!("not painted")));
        });
        let result = rx.recv().await;
        clock.disconnect(id);
        result?
    }

    fn render_png(&self, path: &Path) -> anyhow::Result<()> {
        let (w, h) = (self.window.width() as f32, self.window.height() as f32);
        anyhow::ensure!(w > 0.0 && h > 0.0 && self.window.is_mapped(), "not drawn");
        let snapshot = gtk::Snapshot::new();
        gtk::WidgetPaintable::new(Some(&self.window)).snapshot(&snapshot, w as f64, h as f64);
        let node = snapshot
            .to_node()
            .ok_or_else(|| anyhow::anyhow!("nothing drawn"))?;
        let renderer = self
            .window
            .renderer()
            .ok_or_else(|| anyhow::anyhow!("no renderer"))?;
        let rect = gtk::graphene::Rect::new(0.0, 0.0, w, h);
        renderer
            .render_texture(&node, Some(&rect))
            .save_to_png(path)?;
        Ok(())
    }
}

/// A short buzz from the phone's feedback daemon, as its keyboard gives.
/// Without one nothing happens.
fn buzz() {
    let Some(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok() else {
        return;
    };
    let hints = glib::VariantDict::new(None).end();
    let args = glib::Variant::tuple_from_iter([
        APP_ID.to_variant(),
        "button-pressed".to_variant(),
        hints,
        (-1i32).to_variant(),
    ]);
    bus.call(
        Some("org.sigxcpu.Feedback"),
        "/org/sigxcpu/Feedback",
        "org.sigxcpu.Feedback",
        "TriggerFeedback",
        Some(&args),
        None,
        gio::DBusCallFlags::NONE,
        1000,
        gio::Cancellable::NONE,
        |_| {},
    );
}

fn list_box() -> gtk::ListBox {
    gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .valign(gtk::Align::Start)
        .margin_start(12)
        .margin_end(12)
        .margin_top(12)
        .margin_bottom(12)
        .build()
}

fn scrolled(list: &gtk::ListBox) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .child(list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build()
}

fn nav_row(title: &str, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(glib::markup_escape_text(title))
        .subtitle(subtitle)
        .activatable(true)
        .build();
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// "Volume up" in the middle of a sentence.
fn lower_first(text: &str) -> String {
    if text == "OK" {
        return text.into();
    }
    let mut c = text.chars();
    c.next()
        .map(|f| f.to_lowercase().chain(c).collect())
        .unwrap_or_default()
}

fn find_widget(root: &gtk::Widget, wanted: &dyn Fn(&gtk::Widget) -> bool) -> Option<gtk::Widget> {
    if wanted(root) {
        return Some(root.clone());
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if let Some(found) = find_widget(&c, wanted) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

/// The button with this label or tooltip; "Send*" is any that starts so.
fn find_button(root: &gtk::Widget, text: &str) -> Option<gtk::Button> {
    let is = |found: Option<glib::GString>| {
        found.is_some_and(|f| match text.strip_suffix('*') {
            Some(start) => f.starts_with(start),
            None => f == text,
        })
    };
    find_widget(root, &|w| {
        w.downcast_ref::<gtk::Button>().is_some_and(|b| {
            b.is_mapped() && b.is_sensitive() && (is(b.label()) || is(b.tooltip_text()))
        })
    })
    .and_downcast()
}

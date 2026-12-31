// GTK and WebKit are optional at runtime. Loading them here keeps the server
// and every decoder executable usable on machines without a desktop stack.
use super::{Desktop, ITEMS, Item, State};
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, CString, c_char, c_void},
    path::PathBuf,
    ptr,
};
type P = *mut c_void;
type Str = *const c_char;
const NIL: P = ptr::null_mut();

// All GTK objects and callbacks belong to the main thread. Keep the libraries
// resident until process exit, including during WebKit's exit handlers.
macro_rules! library {
    ($name:ident,$file:literal, $(fn $func:ident($($arg:ty),*) $(-> $out:ty)?;)+) => {
        struct $name { $($func:unsafe extern "C" fn($($arg),*) $(->$out)?,)+ }
        impl $name {
            fn load()->Result<Self,String>{
                unsafe {
                    let handle=libc::dlopen(concat!($file,"\0").as_ptr().cast(),libc::RTLD_LAZY|libc::RTLD_LOCAL);
                    if handle.is_null(){return Err(format!("cannot load {}",$file));}
                    Ok(Self{$($func:{
                        let symbol=libc::dlsym(handle,concat!(stringify!($func),"\0").as_ptr().cast());
                        if symbol.is_null(){return Err(format!("missing {}",stringify!($func)));}
                        std::mem::transmute::<P,unsafe extern "C" fn($($arg),*) $(->$out)?>(symbol)
                    },)+})
                }
            }
        }
    }
}
library!(Gtk,"libgtk-3.so.0",
    fn gtk_init_check(P,P)->i32;
    fn gtk_main();
    fn gtk_main_quit();
    fn gtk_dialog_new()->P;
    fn gtk_dialog_get_content_area(P)->P;
    fn gtk_dialog_add_button(P,Str,i32)->P;
    fn gtk_dialog_run(P)->i32;
    fn gtk_label_new(Str)->P;
    fn gtk_label_set_selectable(P,i32);
    fn gtk_container_set_border_width(P,u32);
    fn gtk_window_new(i32)->P;
    fn gtk_window_set_title(P,Str);
    fn gtk_window_set_default_size(P,i32,i32);
    fn gtk_window_present(P);
    fn gtk_container_add(P,P);
    fn gtk_widget_show_all(P);
    fn gtk_widget_hide(P);
    fn gtk_widget_destroy(P);
    fn gtk_widget_set_sensitive(P,i32);
    fn gtk_menu_new()->P;
    fn gtk_menu_item_new_with_label(Str)->P;
    fn gtk_menu_item_set_label(P,Str);
    fn gtk_menu_shell_append(P,P);
    fn gtk_menu_popup(P,P,P,P,P,u32,u32);
    fn gtk_status_icon_new_from_file(Str)->P;
    fn gtk_status_icon_set_from_file(P,Str);
    fn gtk_status_icon_set_tooltip_text(P,Str);
    fn gtk_status_icon_is_embedded(P)->i32;
    fn g_signal_connect_data(P,Str,P,P,P,i32)->libc::c_ulong;
    fn g_signal_handlers_disconnect_matched(P,u32,u32,u32,P,P,P)->u32;
    fn g_source_remove(u32)->i32;
    fn g_timeout_add(u32,extern "C" fn(P)->i32,P)->u32;
    fn g_free(P);
);
library!(WebKit,"libwebkit2gtk-4.1.so.0",
    fn webkit_web_view_new()->P;
    fn webkit_web_view_load_uri(P,Str);
    fn webkit_web_view_get_user_content_manager(P)->P;
    fn webkit_user_content_manager_register_script_message_handler(P,Str)->i32;
    fn webkit_javascript_result_get_js_value(P)->P;
    fn jsc_value_to_string(P)->*mut c_char;
);
library!(Indicator,"libayatana-appindicator3.so.1",
    fn app_indicator_new(Str,Str,i32)->P;
    fn app_indicator_set_menu(P,P);
    fn app_indicator_set_status(P,i32);
    fn app_indicator_set_title(P,Str);
    fn app_indicator_set_icon_full(P,Str,Str);
);

struct Icons {
    dir: PathBuf,
    paths: [CString; 2],
}
impl Icons {
    fn new() -> std::io::Result<Self> {
        use std::os::unix::ffi::OsStrExt;
        let mut template = std::env::temp_dir()
            .join("simpsdr-XXXXXX")
            .into_os_string()
            .into_encoded_bytes();
        template.push(0);
        if unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let dir = PathBuf::from(std::ffi::OsStr::from_bytes(&template[..template.len() - 1]));
        let paths = ["offline", "online"].map(|name| {
            CString::new(dir.join(format!("{name}.svg")).as_os_str().as_bytes()).unwrap()
        });
        let icons = Self { dir, paths };
        for (path, color) in icons.paths.iter().zip(["#ed4545", "#24ce65"]) {
            std::fs::write(
                std::ffi::OsStr::from_bytes(path.as_bytes()),
                format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><circle cx="16" cy="16" r="13" fill="{color}" stroke="#172432" stroke-width="2"/></svg>"##
                ),
            )?;
        }
        Ok(icons)
    }
}
impl Drop for Icons {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Ui {
    app: Desktop,
    gtk: Gtk,
    web: WebKit,
    indicator: Option<Indicator>,
    icons: Icons,
    main: P,
    decoder: Cell<Option<(P, P)>>,
    menu: P,
    items: [P; 6],
    tray: Cell<P>,
    attached: Cell<bool>,
    previous: RefCell<Option<State>>,
}
impl Ui {
    fn connect(&self, obj: P, signal: &CStr, callback: P) {
        unsafe {
            (self.gtk.g_signal_connect_data)(
                obj,
                signal.as_ptr(),
                callback,
                ptr::from_ref(self).cast_mut().cast(),
                NIL,
                0,
            );
        }
    }
    fn window(&self, win: P, title: &CStr, w: i32, h: i32) -> P {
        unsafe {
            (self.gtk.gtk_window_set_title)(win, title.as_ptr());
            (self.gtk.gtk_window_set_default_size)(win, w, h);
            let view = (self.web.webkit_web_view_new)();
            (self.gtk.gtk_container_add)(win, view);
            (self.gtk.gtk_widget_show_all)(win);
            view
        }
    }
    fn update(&self) {
        let state = self.app.hub.desktop_state();
        if self.previous.borrow().as_ref() == Some(&state) {
            return;
        }
        unsafe {
            let icon = self.icons.paths[state.connected as usize].as_ptr();
            let title = CString::new(state.status).unwrap();
            let tray = self.tray.get();
            if let Some(a) = &self.indicator {
                (a.app_indicator_set_icon_full)(tray, icon, title.as_ptr());
                (a.app_indicator_set_title)(tray, title.as_ptr());
            } else {
                (self.gtk.gtk_status_icon_set_from_file)(tray, icon);
                (self.gtk.gtk_status_icon_set_tooltip_text)(tray, title.as_ptr());
            }
            for (widget, item) in self.items.iter().zip(ITEMS) {
                let (label, enabled) = state.entry(item);
                (self.gtk.gtk_menu_item_set_label)(*widget, CString::new(label).unwrap().as_ptr());
                (self.gtk.gtk_widget_set_sensitive)(*widget, enabled.into());
            }
        }
        self.previous.replace(Some(state));
    }
    fn available(&self) -> bool {
        if self.indicator.is_some() {
            self.attached.get()
        } else {
            unsafe { (self.gtk.gtk_status_icon_is_embedded)(self.tray.get()) != 0 }
        }
    }
}
// The boxed Ui stays at a fixed address throughout gtk_main. Callbacks use
// shared references so nested GTK signals never alias mutable references.
extern "C" fn tick(data: P) -> i32 {
    unsafe { &*data.cast::<Ui>() }.update();
    1
}
extern "C" fn attached(_: P, yes: i32, data: P) {
    unsafe { &*data.cast::<Ui>() }.attached.set(yes != 0);
}
extern "C" fn close(win: P, _: P, data: P) -> i32 {
    let ui = unsafe { &*data.cast::<Ui>() };
    unsafe {
        if win != ui.main {
            ui.decoder.set(None);
            return 0;
        }
        if ui.available() {
            (ui.gtk.gtk_widget_hide)(win);
        } else {
            (ui.gtk.gtk_main_quit)();
        }
    }
    1
}
extern "C" fn activate(widget: P, data: P) {
    let ui = unsafe { &*data.cast::<Ui>() };
    unsafe {
        match ui.items.iter().position(|w| *w == widget).map(|i| ITEMS[i]) {
            Some(Item::Quit) => (ui.gtk.gtk_main_quit)(),
            Some(Item::Show) | None => (ui.gtk.gtk_window_present)(ui.main),
            Some(item) => ui.app.command(item),
        }
    }
}
extern "C" fn popup(_: P, button: u32, time: u32, data: P) {
    let ui = unsafe { &*data.cast::<Ui>() };
    unsafe {
        (ui.gtk.gtk_menu_popup)(ui.menu, NIL, NIL, NIL, NIL, button, time);
    }
}
extern "C" fn open_decoder(_: P, result: P, data: P) {
    let ui = unsafe { &*data.cast::<Ui>() };
    unsafe {
        let raw =
            (ui.web.jsc_value_to_string)((ui.web.webkit_javascript_result_get_js_value)(result));
        if raw.is_null() {
            return;
        }
        let mode = CStr::from_ptr(raw).to_string_lossy().into_owned();
        (ui.gtk.g_free)(raw.cast());
        if !crate::skim::MODES.contains(&mode.as_str()) {
            return;
        }
        let (win, view) = ui.decoder.get().unwrap_or_else(|| {
            let win = (ui.gtk.gtk_window_new)(0);
            let view = ui.window(win, c"SimpSDRdrv · Decoder", 1080, 650);
            ui.connect(win, c"delete-event", close as P);
            ui.decoder.set(Some((win, view)));
            (win, view)
        });
        let url = CString::new(format!("{}#decoder-{mode}", ui.app.url)).unwrap();
        (ui.web.webkit_web_view_load_uri)(view, url.as_ptr());
        (ui.gtk.gtk_window_present)(win);
    }
}

pub fn run(app: Desktop) -> Result<(), String> {
    let gtk = Gtk::load()?;
    unsafe {
        if (gtk.gtk_init_check)(NIL, NIL) == 0 {
            return Err("no graphical display".into());
        }
        let web = WebKit::load()?;
        let indicator = Indicator::load().ok();
        let icons = Icons::new().map_err(|e| e.to_string())?;
        let ui = Box::new(Ui {
            main: (gtk.gtk_window_new)(0),
            menu: (gtk.gtk_menu_new)(),
            items: ITEMS.map(|_| (gtk.gtk_menu_item_new_with_label)(c"".as_ptr())),
            app,
            gtk,
            web,
            indicator,
            icons,
            decoder: Cell::default(),
            tray: Cell::new(NIL),
            previous: RefCell::default(),
            attached: Cell::default(),
        });
        let gtk = &ui.gtk;
        for widget in ui.items {
            (gtk.gtk_menu_shell_append)(ui.menu, widget);
            ui.connect(widget, c"activate", activate as P);
        }
        (gtk.gtk_widget_show_all)(ui.menu);
        let icon = ui.icons.paths[0].as_ptr();
        let tray = if let Some(a) = &ui.indicator {
            let tray = (a.app_indicator_new)(c"simpsdrdrv".as_ptr(), icon, 0);
            ui.connect(tray, c"connection-changed", attached as P);
            (a.app_indicator_set_menu)(tray, ui.menu);
            (a.app_indicator_set_status)(tray, 1);
            tray
        } else {
            let tray = (gtk.gtk_status_icon_new_from_file)(icon);
            ui.connect(tray, c"activate", activate as P);
            ui.connect(tray, c"popup-menu", popup as P);
            tray
        };
        ui.tray.set(tray);
        ui.update();
        let view = ui.window(ui.main, c"SimpSDRdrv · V7", 1280, 840);
        ui.connect(ui.main, c"delete-event", close as P);
        let manager = (ui.web.webkit_web_view_get_user_content_manager)(view);
        ui.connect(
            manager,
            c"script-message-received::simpDecoder",
            open_decoder as P,
        );
        (ui.web
            .webkit_user_content_manager_register_script_message_handler)(
            manager,
            c"simpDecoder".as_ptr(),
        );
        (ui.web.webkit_web_view_load_uri)(
            view,
            CString::new(ui.app.url.as_str()).unwrap().as_ptr(),
        );
        let data = ptr::from_ref(ui.as_ref()).cast_mut().cast();
        let timer = (gtk.g_timeout_add)(250, tick, data);
        (gtk.gtk_main)();
        // Remove every callback before dropping its boxed user data. WebKit
        // may iterate the GLib context again during process teardown.
        (gtk.g_source_remove)(timer);
        const MATCH_DATA: u32 = 1 << 4;
        for widget in ui.items.into_iter().chain([manager, ui.main, tray]) {
            (gtk.g_signal_handlers_disconnect_matched)(widget, MATCH_DATA, 0, 0, NIL, NIL, data);
        }
        if let Some((win, _)) = ui.decoder.take() {
            (gtk.g_signal_handlers_disconnect_matched)(win, MATCH_DATA, 0, 0, NIL, NIL, data);
            (gtk.gtk_widget_destroy)(win);
        }
        (gtk.gtk_widget_destroy)(ui.main);
    }
    Ok(())
}

pub fn warn_duplicate(message: &str) {
    // Only GTK is needed for the warning, even if WebKit is unavailable.
    let Ok(gtk) = Gtk::load() else {
        return;
    };
    unsafe {
        if (gtk.gtk_init_check)(NIL, NIL) == 0 {
            return;
        }
        let dialog = (gtk.gtk_dialog_new)();
        (gtk.gtk_window_set_title)(dialog, c"SimpSDRdrv already running".as_ptr());
        let content = (gtk.gtk_dialog_get_content_area)(dialog);
        (gtk.gtk_container_set_border_width)(content, 20);
        let label = (gtk.gtk_label_new)(CString::new(message).unwrap().as_ptr());
        (gtk.gtk_label_set_selectable)(label, 1);
        (gtk.gtk_container_add)(content, label);
        (gtk.gtk_dialog_add_button)(dialog, c"OK".as_ptr(), -5);
        (gtk.gtk_widget_show_all)(dialog);
        (gtk.gtk_dialog_run)(dialog);
        (gtk.gtk_widget_destroy)(dialog);
    }
}

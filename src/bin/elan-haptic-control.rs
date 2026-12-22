use adw::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;
use serde::Deserialize;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdout, Command, Stdio},
    rc::Rc,
};

#[derive(Deserialize)]
struct Snapshot {
    registers: [u16; 9],
    feedback: bool,
    level: String,
    force: String,
    topzone: bool,
    trackpoint: String,
    restore: String,
}

// 窗口通过匿名管道独占助手，关闭输入端后助手收到 EOF 并退出。
struct Session {
    child: Child,
    output: BufReader<ChildStdout>,
}

impl Session {
    fn start(command: &mut Command) -> Result<Self, String> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("无法启动授权程序，请检查 Polkit 安装。{e}"))?;
        let output = BufReader::new(child.stdout.take().unwrap());
        Ok(Self { child, output })
    }

    fn request(&mut self, args: &[String]) -> std::io::Result<Option<Reply>> {
        let input = self.child.stdin.as_mut().unwrap();
        serde_json::to_writer(&mut *input, args)?;
        input.write_all(b"\n")?;
        input.flush()?;
        let mut line = String::new();
        if self.output.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        Ok(Some(serde_json::from_str(&line)?))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.wait();
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Reply {
    State(Snapshot),
    Failure { error: String },
}

#[derive(Default)]
struct Controller {
    session: RefCell<Option<Session>>,
    busy: Cell<bool>,
    pending: RefCell<VecDeque<Vec<String>>>,
    syncing: Cell<bool>,
    form: RefCell<Option<Form>>,
}

type Connection = Rc<Controller>;

#[derive(Debug, PartialEq)]
enum CommandError {
    Cancelled,
    Failed(String),
}

fn command(session: &mut Option<Session>, args: &[String]) -> Result<Snapshot, CommandError> {
    use CommandError::{Cancelled, Failed};
    if session.is_none() {
        if args[0] != "status" {
            return Err(Failed("授权会话已结束，请重新读取。".into()));
        }
        *session = Some(
            Session::start(Command::new("/usr/bin/pkexec").args([
                "--disable-internal-agent",
                "/usr/bin/elanctl",
                "session",
            ]))
            .map_err(Failed)?,
        );
    }
    let helper = session.as_mut().unwrap();
    match helper.request(args) {
        Ok(Some(Reply::State(s))) => Ok(s),
        Ok(Some(Reply::Failure { error })) => Err(Failed(error)),
        result => {
            let mut helper = session.take().unwrap();
            helper.child.stdin.take();
            let code = helper.child.wait().ok().and_then(|s| s.code());
            Err(match code {
                Some(126) => Cancelled,
                Some(127) => Failed("授权失败，请检查 Polkit 认证代理和安装路径。".into()),
                _ => Failed(match result {
                    Err(e) => format!("助手通信失败，请重新读取。{e}"),
                    _ => "设备助手已退出，请重新读取。".into(),
                }),
            })
        }
    }
}

fn run(window: &adw::ApplicationWindow, connection: Connection, args: Vec<String>) {
    if connection.busy.replace(true) {
        if args[0] != "status" {
            connection.pending.borrow_mut().push_back(args);
        }
        return;
    }
    let startup = !window.is_visible();
    let applying = args[0] != "status";
    let mut session = connection.session.take();
    let weak = window.downgrade();
    glib::spawn_future_local(async move {
        let (session, result, recovered) = gio::spawn_blocking(move || {
            let result = command(&mut session, &args);
            // 写入出错后只读复核，不自动重发修改或再次弹出授权。
            let recovered = if applying && result.is_err() && session.is_some() {
                command(&mut session, &["status".into()]).ok()
            } else {
                None
            };
            (session, result, recovered)
        })
        .await
        .unwrap_or_else(|_| {
            (
                None,
                Err(CommandError::Failed("设备助手意外退出。".into())),
                None,
            )
        });
        let Some(window) = weak.upgrade() else { return };
        connection.session.replace(session);
        connection.busy.set(false);
        if result.is_err() {
            connection.pending.borrow_mut().clear();
        }
        match result {
            Ok(snapshot) => {
                // 旧请求的回读不能覆盖用户在等待期间做出的新选择。
                let next = connection.pending.borrow_mut().pop_front();
                if let Some(args) = next {
                    run(&window, connection, args);
                    return;
                }
                settings(&window, snapshot, false, connection);
                if startup {
                    window.present();
                }
            }
            Err(CommandError::Cancelled) => {
                if startup {
                    window.destroy();
                } else if applying {
                    show_retry(&window, connection);
                }
            }
            Err(CommandError::Failed(message)) => {
                let title = if applying {
                    if let Some(snapshot) = recovered {
                        settings(&window, snapshot, false, connection);
                        "设置失败，已重新读取"
                    } else {
                        show_retry(&window, connection);
                        "无法确认当前设置"
                    }
                } else {
                    "未能读取触摸板"
                };
                let dialog = adw::MessageDialog::new(Some(&window), Some(title), Some(&message));
                dialog.add_response("close", "关闭");
                if startup {
                    dialog.connect_response(None, move |_, _| window.destroy());
                }
                dialog.present();
            }
        }
    });
}

// Debian 12 的 libadwaita 1.2 尚无 ToolbarView 和 SwitchRow。
#[cfg(feature = "adw14")]
type Toggle = adw::SwitchRow;
#[cfg(not(feature = "adw14"))]
type Toggle = gtk::Switch;

fn set_page(
    window: &adw::ApplicationWindow,
    header: &adw::HeaderBar,
    page: &impl IsA<gtk::Widget>,
) {
    #[cfg(feature = "adw14")]
    let view = {
        let view = adw::ToolbarView::new();
        view.add_top_bar(header);
        view.set_content(Some(page));
        view
    };
    #[cfg(not(feature = "adw14"))]
    let view = {
        let view = gtk::Box::new(gtk::Orientation::Vertical, 0);
        view.append(header);
        page.set_vexpand(true);
        view.append(page);
        view
    };
    window.set_content(Some(&view));
}

fn show_retry(window: &adw::ApplicationWindow, connection: Connection) {
    connection.form.take();
    let retry = gtk::Button::with_label("重新读取");
    retry.set_halign(gtk::Align::Center);
    let weak = window.downgrade();
    retry.connect_clicked(move |_| {
        if let Some(win) = weak.upgrade() {
            run(&win, connection.clone(), vec!["status".into()]);
        }
    });
    let page = adw::StatusPage::builder()
        .title("无法确认触摸板状态")
        .child(&retry)
        .build();
    set_page(window, &adw::HeaderBar::new(), &page);
}

#[derive(Clone)]
struct Controls {
    window: glib::WeakRef<adw::ApplicationWindow>,
    connection: std::rc::Weak<Controller>,
    demo: bool,
}

impl Controls {
    fn update(&self, key: &str, value: &str) {
        let Some(connection) = self.connection.upgrade() else {
            return;
        };
        if self.demo || connection.syncing.get() {
            return;
        }
        if let Some(window) = self.window.upgrade() {
            run(
                &window,
                connection,
                vec!["apply".into(), format!("{key}={value}")],
            );
        }
    }

    fn toggle(
        &self,
        group: &adw::PreferencesGroup,
        key: &'static str,
        title: &str,
        subtitle: &str,
        initial: bool,
    ) -> Toggle {
        #[cfg(feature = "adw14")]
        let row = adw::SwitchRow::builder()
            .title(title)
            .subtitle(subtitle)
            .active(initial)
            .build();
        #[cfg(feature = "adw14")]
        group.add(&row);
        #[cfg(not(feature = "adw14"))]
        let row = {
            let action = adw::ActionRow::builder()
                .title(title)
                .subtitle(subtitle)
                .build();
            let switch = gtk::Switch::builder()
                .active(initial)
                .valign(gtk::Align::Center)
                .build();
            action.add_suffix(&switch);
            action.set_activatable_widget(Some(&switch));
            group.add(&action);
            switch
        };
        let edits = self.clone();
        row.connect_active_notify(move |row| {
            let value = row.is_active();

            let setting = match (key, value) {
                ("restore", true) => "always",
                ("restore", false) => "off",
                (_, true) => "true",
                (_, false) => "false",
            };
            edits.update(key, setting);
        });
        row
    }

    // 三个菜单共用相同的布局。当前值可以不在列表中，此时不勾选任何项。
    fn choice(
        &self,
        group: &adw::PreferencesGroup,
        key: &'static str,
        title: &str,
        subtitle: &str,
        initial: &str,
        choices: &'static [(&str, &str)],
    ) -> Choice {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(subtitle)
            .activatable(true)
            .build();
        row.add_css_class("combo");
        let label = gtk::Label::new(None);
        row.add_suffix(&label);
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        let popover = gtk::Popover::builder().child(&list).has_arrow(true).build();
        popover.add_css_class("menu");
        // 与 ComboRow 使用相同的箭头和弹出菜单定位。
        let anchor = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        anchor.set_valign(gtk::Align::Center);
        let arrow = gtk::Image::from_icon_name("pan-down-symbolic");
        arrow.add_css_class("dropdown-arrow");
        anchor.append(&arrow);
        anchor.append(&popover);
        row.add_suffix(&anchor);
        let weak = popover.downgrade();
        row.connect_activated(move |_| {
            if let Some(popover) = weak.upgrade() {
                popover.popup();
            }
        });
        let mut items = Vec::new();
        for &(_, title) in choices {
            let item = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            item.append(&gtk::Label::new(Some(title)));
            let check = gtk::Image::from_icon_name("object-select-symbolic");
            item.append(&check);
            let option = gtk::ListBoxRow::builder().child(&item).build();
            list.append(&option);
            items.push((option, check));
        }
        let choice = Choice {
            label,
            items,
            choices,
        };
        choice.sync(initial);
        let edits = self.clone();
        let display = choice.clone();
        let weak = popover.downgrade();
        list.connect_row_activated(move |_, item| {
            if let Some(popover) = weak.upgrade() {
                popover.popdown();
            }
            let (value, title) = choices[item.index() as usize];
            if display.label.text() != title {
                display.sync(value);
                edits.update(key, value);
            }
        });
        group.add(&row);
        choice
    }
}

#[derive(Clone)]
struct Choice {
    label: gtk::Label,
    items: Vec<(gtk::ListBoxRow, gtk::Image)>,
    choices: &'static [(&'static str, &'static str)],
}

impl Choice {
    fn sync(&self, value: &str) {
        let mut text = if value == "original" {
            "默认"
        } else {
            "保留当前值"
        };
        for ((item, check), &(entry, title)) in self.items.iter().zip(self.choices) {
            let selected = value == entry;
            if selected {
                text = title;
            }
            item.update_state(&[gtk::accessible::State::Selected(Some(selected))]);
            check.set_opacity(if selected { 1.0 } else { 0.0 });
        }
        self.label.set_text(text);
    }
}

struct Form {
    feedback: Toggle,
    level: Choice,
    force: Choice,
    topzone: Toggle,
    trackpoint: Choice,
    restore: Toggle,
    readouts: Vec<gtk::Label>,
}

impl Form {
    fn sync(&self, snapshot: &Snapshot) {
        self.feedback.set_active(snapshot.feedback);
        self.level.sync(&snapshot.level);
        self.force.sync(&snapshot.force);
        self.topzone.set_active(snapshot.topzone);
        self.trackpoint.sync(&snapshot.trackpoint);
        self.restore.set_active(snapshot.restore == "always");
        for (label, value) in self.readouts.iter().zip(snapshot.registers) {
            let text = format!("0x{value:04X}   {value}");
            if label.text() != text {
                label.set_text(&text);
            }
        }
    }
}

fn details(registers: [u16; 9]) -> (adw::PreferencesGroup, Vec<gtk::Label>) {
    let mut readouts = Vec::new();
    let group = adw::PreferencesGroup::new();
    let expander = adw::ExpanderRow::builder()
        .title("硬件参数")
        .subtitle("查看最近读取的触摸板参数")
        .build();
    let labels = [
        "0101  设备身份",
        "0103  设备校验",
        "03A1  控制开关",
        "03A2  触摸板按下",
        "03A3  触摸板松开",
        "03A4  拖拽释放",
        "03A9  小红点按下",
        "03AA  小红点松开",
        "03AB  振动强度",
    ];
    for (label, value) in labels.into_iter().zip(registers) {
        let row = adw::ActionRow::builder().title(label).build();
        let readout = gtk::Label::new(Some(&format!("0x{value:04X}   {value}")));
        readout.add_css_class("monospace");
        readout.set_selectable(true);
        row.add_suffix(&readout);
        readouts.push(readout);
        expander.add_row(&row);
    }
    group.add(&expander);
    (group, readouts)
}

fn settings(
    window: &adw::ApplicationWindow,
    snapshot: Snapshot,
    demo: bool,
    connection: Connection,
) {
    if let Some(form) = connection.form.borrow().as_ref() {
        connection.syncing.set(true);
        form.sync(&snapshot);
        connection.syncing.set(false);
        return;
    }
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(
        "ELAN 触摸板",
        if demo {
            "演示模式 · 未连接硬件"
        } else {
            "ELAN06A0 · 04F3:3231"
        },
    );
    header.set_title_widget(Some(&title));
    let edits = Controls {
        window: window.downgrade(),
        connection: Rc::downgrade(&connection),
        demo,
    };

    let page = gtk::Box::new(gtk::Orientation::Vertical, 24);
    page.set_margin_top(20);
    page.set_margin_bottom(16);
    page.set_margin_start(12);
    page.set_margin_end(12);
    let haptic = adw::PreferencesGroup::builder().title("触觉反馈").build();
    let feedback = edits.toggle(
        &haptic,
        "feedback",
        "点击振动",
        "按下触摸板时提供振动反馈",
        snapshot.feedback,
    );
    let level = edits.choice(
        &haptic,
        "level",
        "振动强度",
        "调节点击时的振动强弱",
        &snapshot.level,
        &[("0", "0"), ("1", "1"), ("2", "2"), ("3", "3"), ("4", "4")],
    );
    page.append(&haptic);

    const FORCES: &[(&str, &str)] = &[("low", "轻"), ("middle", "中"), ("high", "重")];
    let pressure = adw::PreferencesGroup::builder().title("按压力度").build();
    let force = edits.choice(
        &pressure,
        "force",
        "触摸板",
        "调节触发点击所需的按压力度",
        &snapshot.force,
        FORCES,
    );
    let topzone = edits.toggle(
        &pressure,
        "topzone",
        "启用小红点按键",
        "将触摸板顶部用作小红点的左、中、右键",
        snapshot.topzone,
    );
    let trackpoint = edits.choice(
        &pressure,
        "trackpoint",
        "小红点按键",
        "调节触发顶部按键所需的按压力度",
        &snapshot.trackpoint,
        FORCES,
    );
    page.append(&pressure);

    let restore = adw::PreferencesGroup::builder().title("高级选项").build();
    let restore_switch = edits.toggle(
        &restore,
        "restore",
        "自动恢复设置",
        "开机或触摸板重新连接时，恢复在这里保存的设置",
        snapshot.restore == "always",
    );
    page.append(&restore);
    let (details, readouts) = details(snapshot.registers);
    page.append(&details);
    connection.form.replace(Some(Form {
        feedback,
        level,
        force,
        topzone,
        trackpoint,
        restore: restore_switch,
        readouts,
    }));
    let backup = adw::PreferencesGroup::new();
    let reset = gtk::Button::with_label("恢复初始设置…");
    reset.set_halign(gtk::Align::Center);
    reset.add_css_class("destructive-action");
    let weak = window.downgrade();
    reset.connect_clicked(move |_| {
        if demo {
            return;
        }
        let Some(win) = weak.upgrade() else {
            return;
        };
        let dialog = adw::MessageDialog::new(
            Some(&win),
            Some("恢复初始设置？"),
            Some("将恢复本工具首次修改前的触摸板和小红点设置，并关闭自动恢复。"),
        );
        dialog.add_response("cancel", "取消");
        dialog.add_response("reset", "恢复");
        dialog.set_close_response("cancel");
        dialog.set_default_response(Some("cancel"));
        dialog.set_response_appearance("reset", adw::ResponseAppearance::Destructive);
        let session = connection.clone();
        dialog.connect_response(Some("reset"), move |_, _| {
            run(&win, session.clone(), vec!["reset".into()])
        });
        dialog.present();
    });
    backup.add(&reset);
    page.append(&backup);
    reset.set_sensitive(!demo);
    let clamp = adw::Clamp::builder().maximum_size(600).child(&page).build();
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&clamp)
        .build();
    // 内容放得下时阻止触摸板的边缘回弹，展开读数或缩小窗口后仍可滚动。
    let adjustment = scroll.vadjustment();
    let events = gtk::EventControllerLegacy::new();
    events.set_propagation_phase(gtk::PropagationPhase::Capture);
    events.connect_event(move |_, event| {
        if event.event_type() == gtk::gdk::EventType::Scroll
            && adjustment.upper() - adjustment.lower() <= adjustment.page_size()
        {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    scroll.add_controller(events);
    set_page(window, &header, &scroll);
}

fn activate(app: &adw::Application, demo: bool) {
    // 首次读取期间窗口已注册但不可见，重复启动不再申请授权。
    if let Some(win) = app
        .active_window()
        .or_else(|| app.windows().into_iter().next())
    {
        if win.is_visible() {
            win.present();
        }
        return;
    }
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("ELAN 触摸板")
        .default_width(620)
        .default_height(760)
        .build();
    if demo {
        let sample = Snapshot {
            registers: [13, 4864, 823, 160, 128, 60, 110, 66, 12336],
            feedback: true,
            level: "3".into(),
            force: "middle".into(),
            topzone: true,
            trackpoint: "middle".into(),
            restore: "off".into(),
        };
        settings(&window, sample, true, Connection::default());
        window.present();
    } else {
        run(&window, Connection::default(), vec!["status".into()]);
    }
}

fn main() -> glib::ExitCode {
    let demo = std::env::args().any(|arg| arg == "--demo");
    let app = adw::Application::builder()
        .application_id("org.elan.HapticControl")
        .flags(if demo {
            gio::ApplicationFlags::NON_UNIQUE
        } else {
            gio::ApplicationFlags::empty()
        })
        .build();
    app.connect_activate(move |app| activate(app, demo));
    app.run_with_args(&["elan-haptic-control"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "需要图形会话，可用 Xvfb 运行"]
    fn rapid_edits_keep_page_and_focus() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        let window = adw::ApplicationWindow::builder()
            .application(&app)
            .default_width(620)
            .default_height(760)
            .build();
        let mut mock = Command::new("sh");
        mock.args(["-c", r#"
            for expected in status feedback=false level=0 force=low trackpoint=high feedback=true; do
                read -r line || exit 1
                case "$line" in *"$expected"*) ;; *) exit 1;; esac
                echo '{"registers":[13,4864,823,160,128,60,110,66,12336],"feedback":true,"topzone":true,"level":"3","force":"middle","trackpoint":"middle","restore":"off"}'
            done
        "#]);
        let connection = Connection::default();
        let mut session = Some(Session::start(&mut mock).unwrap());
        let initial = command(&mut session, &["status".into()]).unwrap();
        connection.session.replace(session);
        settings(&window, initial, false, connection.clone());
        window.present();
        let page = window.content().unwrap();
        {
            let form = connection.form.borrow();
            let form = form.as_ref().unwrap();
            for choice in [&form.level, &form.force, &form.trackpoint] {
                let popover = choice.items[0]
                    .0
                    .ancestor(gtk::Popover::static_type())
                    .unwrap()
                    .downcast::<gtk::Popover>()
                    .unwrap();
                assert!(popover.has_arrow());
                assert!(popover.has_css_class("menu"));
            }
            form.feedback.grab_focus();
            form.feedback.set_active(false);
            form.level.items[0].0.activate();
            form.force.items[0].0.activate();
            form.trackpoint.items[2].0.activate();
            form.feedback.set_active(true);
        }
        assert!(window.is_sensitive());
        assert_eq!(connection.pending.borrow().len(), 4);
        let focus = gtk::prelude::GtkWindowExt::focus(&window).unwrap();
        let context = glib::MainContext::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while connection.busy.get() {
            assert!(std::time::Instant::now() < deadline);
            context.iteration(false);
        }
        assert_eq!(window.content().unwrap(), page);
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).unwrap(), focus);
        let level = connection.form.borrow().as_ref().unwrap().level.clone();
        assert_eq!(level.label.text(), "3");
        assert_eq!(level.items[3].1.opacity(), 1.0);
        level.sync("original");
        assert_eq!(level.label.text(), "默认");
        assert_eq!(level.items.len(), 5);
        assert!(level.items.iter().all(|(_, check)| check.opacity() == 0.0));
        assert!(!connection.busy.get());
        assert!(connection.session.borrow().is_some());
        window.destroy();
    }

    #[test]
    fn reuses_helper_across_requests_and_errors() {
        let mut mock = Command::new("sh");
        mock.args(["-c",r#"
            while read -r args; do
                if [ "$args" = '["reset"]' ]; then
                    echo '{"error":"没有备份"}'
                else
                    echo '{"registers":[13,4864,823,160,128,60,110,66,12336],"feedback":true,"topzone":true,"level":"3","force":"middle","trackpoint":"middle","restore":"off"}'
                fi
            done
        "#]);
        let mut session = Some(Session::start(&mut mock).unwrap());
        let pid = session.as_ref().unwrap().child.id();
        assert_eq!(
            command(&mut session, &["status".into()]).unwrap().level,
            "3"
        );
        assert_eq!(
            command(&mut session, &["reset".into()]).err().unwrap(),
            CommandError::Failed("没有备份".into())
        );
        assert!(command(&mut session, &["apply".into(), "level=3".into()]).is_ok());
        assert_eq!(session.unwrap().child.id(), pid);
    }

    #[test]
    fn cancellation_closes_session_without_retrying_writes() {
        let mut session = Some(
            Session::start(Command::new("sh").args(["-c", "read -r args; exit 126"])).unwrap(),
        );
        assert_eq!(
            command(&mut session, &["status".into()]).err().unwrap(),
            CommandError::Cancelled
        );
        assert!(session.is_none());
        assert!(command(&mut session, &["reset".into()]).is_err());
    }
}

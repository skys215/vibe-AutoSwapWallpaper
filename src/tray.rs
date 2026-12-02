use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    TrayIconBuilder,
};

pub fn create() -> tray_icon::TrayIcon {
    let menu = Menu::new();
    let settings = MenuItem::new("打开设置", true, None);
    let quit = MenuItem::new("退出", true, None);
    menu.append(&settings).unwrap();
    menu.append(&quit).unwrap();
    let _ = MenuEvent::receiver();
    TrayIconBuilder::new()
        .with_tooltip("AutoSwapWallpaper")
        .with_menu(Box::new(menu))
        .build()
        .expect("创建系统托盘失败")
}

//! Notifications du système, avec un clic qui nous revient.

pub use imp::{init, show};

#[cfg(windows)]
mod imp {
    use tauri::AppHandle;
    use tauri_plugin_notification::NotificationExt;

    pub fn init(app: &AppHandle) {
        let handle = app.clone();
        let _ = app.notification().on_action(move |action| {
            if let Some(n) = action.notification() {
                crate::desktop::notification_clicked(&handle, n.id() as u64);
            }
        });
    }

    pub fn show(app: &AppHandle, id: u64, title: &str, body: &str) {
        let _ = app.notification().builder().id(id as i32).title(title).body(body).show();
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use block2::{DynBlock, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{AnyThread, DefinedClass, define_class, msg_send};
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions,
        UNNotificationRequest, UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };
    use tauri::AppHandle;

    define_class!(
        // SAFETY : NSObject n'impose rien, et la classe n'a pas de Drop.
        #[unsafe(super(NSObject))]
        #[name = "SkyDropNotificationDelegate"]
        #[ivars = AppHandle]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn clicked(&self, _: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
                if let Ok(id) = response.notification().request().identifier().to_string().parse() {
                    crate::desktop::notification_clicked(self.ivars(), id);
                }
                done.call(());
            }

            /// Sans cela, macOS se tait quand notre fenêtre est au premier plan.
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn present(
                &self,
                _: &UNUserNotificationCenter,
                _: &UNNotification,
                done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
            }
        }
    );

    /// macOS exige une vraie app (.app) : rien en développement.
    fn center() -> Option<Retained<UNUserNotificationCenter>> {
        NSBundle::mainBundle().bundleIdentifier()?;
        Some(UNUserNotificationCenter::currentNotificationCenter())
    }

    pub fn init(app: &AppHandle) {
        let Some(center) = center() else { return };
        let this = Delegate::alloc().set_ivars(app.clone());
        // SAFETY : initialisation standard de NSObject.
        let delegate: Retained<Delegate> = unsafe { msg_send![super(this), init] };
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // Le centre ne garde qu'une référence faible ; le nôtre vit autant que l'app.
        std::mem::forget(delegate);
        let answered = RcBlock::new(|granted: Bool, error: *mut NSError| {
            // SAFETY : pointeur nul ou erreur valide pendant l'appel.
            let error = unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
            eprintln!("notifications autorisées : {} {}", granted.as_bool(), error.unwrap_or_default());
        });
        center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &answered);
    }

    pub fn show(_: &AppHandle, id: u64, title: &str, body: &str) {
        let Some(center) = center() else { return };
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&id.to_string()),
            &content,
            None,
        );
        let sent = RcBlock::new(|error: *mut NSError| {
            // SAFETY : pointeur nul ou erreur valide pendant l'appel.
            if let Some(e) = unsafe { error.as_ref() } {
                eprintln!("notification refusée : {}", e.localizedDescription());
            }
        });
        center.addNotificationRequest_withCompletionHandler(&request, Some(&sent));
    }
}

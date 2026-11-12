use hyperpane_core::{NotificationAction, NotificationCategory};
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSSet, NSString};
use objc2_user_notifications::{
    UNNotificationAction, UNNotificationActionOptions, UNNotificationCategory,
    UNNotificationCategoryOptions, UNTextInputNotificationAction, UNUserNotificationCenter,
};

/// Gives iOS the categories the app declares, whose actions it offers on
/// notifications of each category.
pub(super) fn register(categories: &[NotificationCategory]) {
    let categories: Vec<_> = categories.iter().map(category).collect();
    UNUserNotificationCenter::currentNotificationCenter()
        .setNotificationCategories(&NSSet::from_retained_slice(&categories));
}

fn category(declared: &NotificationCategory) -> Retained<UNNotificationCategory> {
    let actions: Vec<_> = declared.actions.iter().map(action).collect();
    UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
        &NSString::from_str(&declared.id),
        &NSArray::from_retained_slice(&actions),
        &NSArray::new(),
        UNNotificationCategoryOptions::empty(),
    )
}

fn action(declared: &NotificationAction) -> Retained<UNNotificationAction> {
    let mut options = UNNotificationActionOptions::empty();
    options.set(UNNotificationActionOptions::Foreground, declared.foreground);
    options.set(
        UNNotificationActionOptions::Destructive,
        declared.destructive,
    );
    let identifier = NSString::from_str(&declared.id);
    let title = NSString::from_str(&declared.title);
    let Some(input) = &declared.input else {
        return UNNotificationAction::actionWithIdentifier_title_options(
            &identifier,
            &title,
            options,
        );
    };
    let reply =
        UNTextInputNotificationAction::actionWithIdentifier_title_options_textInputButtonTitle_textInputPlaceholder(
            &identifier,
            &title,
            options,
            &NSString::from_str(&input.button),
            &NSString::from_str(&input.placeholder),
        );
    Retained::into_super(reply)
}

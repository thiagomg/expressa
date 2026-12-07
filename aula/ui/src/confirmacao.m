#import <AppKit/AppKit.h>

void expressa_confirmar(void *parent, const char *title, const char *detail,
                         const char *save, int default_save,
                         void (*complete)(void *, int), void *context)
{
    NSWindow *window = (__bridge NSWindow *)parent;
    if (window.attachedSheet != nil) {
        complete(context, 0);
        return;
    }

    NSAlert *alert = [[NSAlert alloc] init];
    alert.alertStyle = NSAlertStyleWarning;
    alert.messageText = [NSString stringWithUTF8String:title];
    alert.informativeText = [NSString stringWithUTF8String:detail];
    NSButton *save_button = [alert addButtonWithTitle:[NSString stringWithUTF8String:save]];
    NSButton *cancel = [alert addButtonWithTitle:@"Cancelar"];
    NSButton *discard = [alert addButtonWithTitle:@"Descartar"];
    cancel.keyEquivalent = @"\033";
    if (@available(macOS 11.0, *)) {
        discard.hasDestructiveAction = YES;
    }
    if (!default_save) {
        save_button.keyEquivalent = @"";
        alert.window.defaultButtonCell = (NSButtonCell *)cancel.cell;
    }

    [alert beginSheetModalForWindow:window completionHandler:^(NSModalResponse response) {
        int choice = 0;
        if (response == NSAlertFirstButtonReturn)
            choice = 2;
        else if (response == NSAlertThirdButtonReturn)
            choice = 1;
        complete(context, choice);
    }];
}

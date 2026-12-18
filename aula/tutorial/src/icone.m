#import <AppKit/AppKit.h>

// Only the running tutorial gets this Dock icon. The bundle belongs to Aula.
void expressa_icone_tutorial(const unsigned char *png, size_t len)
{
    NSData *data = [NSData dataWithBytes:png length:len];
    NSImage *logo = [[NSImage alloc] initWithData:data];
    if (!logo) return;

    NSApp.applicationIconImage = [NSImage imageWithSize:NSMakeSize(512, 512)
                                               flipped:NO
                                        drawingHandler:^BOOL(NSRect bounds) {
        CGFloat height = bounds.size.width * logo.size.height / logo.size.width;
        [logo drawInRect:NSInsetRect(bounds, 0, (bounds.size.height - height) / 2)];

        // The pages meet at the spine, without a surrounding tile.
        NSBezierPath *page = [NSBezierPath bezierPath];
        [page moveToPoint:NSMakePoint(390, 28)];
        [page curveToPoint:NSMakePoint(495, 34)
             controlPoint1:NSMakePoint(423, 44) controlPoint2:NSMakePoint(461, 46)];
        [page lineToPoint:NSMakePoint(495, 161)];
        [page curveToPoint:NSMakePoint(390, 156)
             controlPoint1:NSMakePoint(461, 184) controlPoint2:NSMakePoint(420, 182)];
        [page closePath];

        NSColor *fold = [NSColor colorWithSRGBRed:0.83 green:0.86 blue:0.91 alpha:1];
        NSGradient *paper = [[NSGradient alloc] initWithStartingColor:fold
                                                         endingColor:NSColor.whiteColor];
        NSAffineTransform *mirror = [NSAffineTransform transform];
        [mirror translateXBy:780 yBy:0];
        [mirror scaleXBy:-1 yBy:1];
        for (int direction = 1; direction >= -1; direction -= 2) {
            NSBezierPath *edge = [page copy];
            NSAffineTransform *offset = [NSAffineTransform transform];
            [offset translateXBy:0 yBy:-4];
            [edge transformUsingAffineTransform:offset];
            [fold setFill];
            [edge fill];
            [paper drawInBezierPath:page angle:direction == 1 ? 0 : 180];
            [page transformUsingAffineTransform:mirror];
        }

        return YES;
    }];
}

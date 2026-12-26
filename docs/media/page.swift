// A web page as a PNG, drawn by the system's own WebKit: what `cargo xtask media` pictures a report with.
//
//     swift docs/media/page.swift PAGE.html OUT.png WIDTH SCALE light|dark

import AppKit
import WebKit

let given = CommandLine.arguments
precondition(given.count == 6, "PAGE.html OUT.png WIDTH SCALE light|dark")

final class Picture: NSObject, WKNavigationDelegate {
    func webView(_ view: WKWebView, didFinish _: WKNavigation!) {
        view.evaluateJavaScript("document.documentElement.getBoundingClientRect().height") { height, _ in
            guard let height = height as? Double else { fatalError("the page has no height") }
            view.frame.size.height = (height * view.pageZoom).rounded(.up)
            // It's laid out again for the new height before it's drawn.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { self.take(view) }
        }
    }

    private func take(_ view: WKWebView) {
        view.takeSnapshot(with: nil) { image, error in
            guard let data = image?.tiffRepresentation, let bits = NSBitmapImageRep(data: data),
                let png = bits.representation(using: .png, properties: [:])
            else { fatalError("no picture: \(String(describing: error))") }
            do {
                try png.write(to: URL(fileURLWithPath: given[2]))
            } catch {
                fatalError("\(error)")
            }
            exit(0)
        }
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let (wide, scale) = (Double(given[3]) ?? 1000, Double(given[4]) ?? 1)
let look = NSAppearance(named: given[5] == "dark" ? .darkAqua : .aqua)
let view = WKWebView(frame: NSRect(x: 0, y: 0, width: wide * scale, height: 900))
view.pageZoom = scale
let window = NSWindow(contentRect: view.frame, styleMask: [.borderless], backing: .buffered, defer: false)
window.appearance = look
window.contentView = view
let picture = Picture()
view.navigationDelegate = picture
let page = URL(fileURLWithPath: given[1])
view.loadFileURL(page, allowingReadAccessTo: page)
app.run()

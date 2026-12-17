// Drives the running app through the macOS accessibility tree, the way a person clicks it.
// Used by eval/app/run.py (Issue #175). Build: swiftc -O eval/app/axdrive.swift -o axdrive
//
//   axdrive press <pid> <text> [seconds]   press the first button whose label contains <text>
//   axdrive wait  <pid> <text> [seconds]   wait until some element shows <text>
//   axdrive dump  <pid>                    print the tree (roles and labels) for debugging
//
// Exit codes: 0 done, 1 not found before the timeout, 2 bad arguments or no accessibility access.
import ApplicationServices
import Foundation

func attr(_ el: AXUIElement, _ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(el, name as CFString, &value) == .success ? value : nil
}

func text(_ el: AXUIElement, _ name: String) -> String {
    (attr(el, name) as? String) ?? ""
}

func children(_ el: AXUIElement) -> [AXUIElement] {
    (attr(el, kAXChildrenAttribute) as? [AXUIElement]) ?? []
}

/// Every label an element shows: its title, description and value, and the text of its children
/// (a web button often keeps its words in a child static text).
func labels(_ el: AXUIElement, depth: Int = 0) -> [String] {
    var out = [text(el, kAXTitleAttribute), text(el, kAXDescriptionAttribute), text(el, kAXValueAttribute)]
    if depth < 4 {
        for child in children(el) { out += labels(child, depth: depth + 1) }
    }
    return out.filter { !$0.isEmpty }
}

func walk(_ el: AXUIElement, depth: Int = 0, _ visit: (AXUIElement, Int) -> Bool) -> Bool {
    if visit(el, depth) { return true }
    if depth > 60 { return false }
    for child in children(el) where walk(child, depth: depth + 1, visit) { return true }
    return false
}

func find(_ app: AXUIElement, _ needle: String, buttonsOnly: Bool) -> AXUIElement? {
    var found: AXUIElement?
    _ = walk(app) { el, _ in
        let role = text(el, kAXRoleAttribute)
        if buttonsOnly && role != kAXButtonRole { return false }
        if !buttonsOnly && role == kAXApplicationRole { return false }
        let own = buttonsOnly ? labels(el) : [text(el, kAXTitleAttribute), text(el, kAXDescriptionAttribute), text(el, kAXValueAttribute)]
        if own.contains(where: { $0.contains(needle) }) {
            // A disabled button is shown but cannot be pressed yet; keep looking until it is enabled.
            if buttonsOnly, (attr(el, kAXEnabledAttribute) as? Bool) == false { return false }
            found = el
            return true
        }
        return false
    }
    return found
}

let args = CommandLine.arguments
guard args.count >= 3, let pid = pid_t(args[2]) else {
    FileHandle.standardError.write("usage: axdrive press|wait|dump <pid> [text] [seconds]\n".data(using: .utf8)!)
    exit(2)
}
guard AXIsProcessTrusted() else {
    FileHandle.standardError.write("axdrive: this process has no accessibility permission\n".data(using: .utf8)!)
    exit(2)
}
let app = AXUIElementCreateApplication(pid)
// The web view builds its accessibility tree only once something asks for it.
AXUIElementSetAttributeValue(app, "AXEnhancedUserInterface" as CFString, kCFBooleanTrue)
AXUIElementSetAttributeValue(app, "AXManualAccessibility" as CFString, kCFBooleanTrue)

switch args[1] {
case "dump":
    _ = walk(app) { el, depth in
        // The subrole tells an error line (role="alert" → AXApplicationAlert) from other groups.
        let subrole = text(el, kAXSubroleAttribute)
        let role = text(el, kAXRoleAttribute) + (subrole.isEmpty ? "" : "[\(subrole)]")
        let own = [text(el, kAXTitleAttribute), text(el, kAXDescriptionAttribute), text(el, kAXValueAttribute)]
            .filter { !$0.isEmpty }.map { String($0.prefix(80)) }
        print(String(repeating: "  ", count: min(depth, 30)) + role + (own.isEmpty ? "" : " " + own.joined(separator: " | ")))
        return false
    }
case "press", "wait":
    guard args.count >= 4 else { exit(2) }
    let needle = args[3]
    let seconds = args.count >= 5 ? Double(args[4]) ?? 30 : 30
    let deadline = Date().addingTimeInterval(seconds)
    while Date() < deadline {
        if let el = find(app, needle, buttonsOnly: args[1] == "press") {
            if args[1] == "press" {
                let result = AXUIElementPerformAction(el, kAXPressAction as CFString)
                guard result == .success else {
                    print("axdrive: pressing \"\(needle)\" failed (\(result.rawValue))")
                    exit(1)
                }
            }
            print("axdrive: \(args[1]) \"\(needle)\" ok")
            exit(0)
        }
        Thread.sleep(forTimeInterval: 0.5)
    }
    print("axdrive: \"\(needle)\" not found within \(Int(seconds)) s")
    exit(1)
default:
    exit(2)
}

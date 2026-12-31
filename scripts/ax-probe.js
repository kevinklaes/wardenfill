// Prints, as JSON, what macOS Accessibility and the browser's AppleScript
// report for the focused element of the frontmost app. No build needed:
//   osascript -l JavaScript scripts/ax-probe.js
// Needs Accessibility permission for the app running it (Terminal) and
// Automation permission for System Events and the browser.
//
// System Events can fail to convert some attribute values (a URL among
// them) even when the attribute exists, so for each web area this reports
// whether AXURL is listed, its value, and the conversion error if any.
// `wardenfill probe` reads the same attributes natively and is the final
// word.

function attr(el, name) {
  try {
    return el.attributes.byName(name).value();
  } catch (e) {
    return null;
  }
}

function str(v) {
  return v === null || v === undefined ? null : String(v);
}

function webArea(el) {
  var info = { url: null, url_error: null, has_axurl: null, attributes: null };
  try {
    var names = el.attributes.name();
    info.attributes = names;
    info.has_axurl = names.indexOf("AXURL") >= 0;
  } catch (e) {
    info.attributes = "error: " + e;
  }
  try {
    info.url = str(el.attributes.byName("AXURL").value());
  } catch (e) {
    info.url_error = String(e);
  }
  return info;
}

function run(argv) {
  var se = Application("System Events");
  var proc = se.processes.whose({ frontmost: true })[0];
  var out = { app: proc.name(), bundle_id: proc.bundleIdentifier(), focused: null, web_areas: [], web_area_urls: [], ancestry: [], script_url: null, script_error: null };

  var el = attr(proc, "AXFocusedUIElement");
  if (el) {
    out.focused = {
      role: str(attr(el, "AXRole")),
      subrole: str(attr(el, "AXSubrole")),
      placeholder: str(attr(el, "AXPlaceholderValue")),
      description: str(attr(el, "AXDescription")),
    };
    if (out.focused.role === "AXWebArea") out.web_areas.push(webArea(el));
    var cur = attr(el, "AXParent");
    for (var i = 0; i < 80 && cur; i++) {
      var role = str(attr(cur, "AXRole"));
      out.ancestry.push(role);
      if (role === "AXWebArea") out.web_areas.push(webArea(cur));
      if (role === "AXWindow" || role === "AXApplication") break;
      cur = attr(cur, "AXParent");
    }
  }
  out.web_area_urls = out.web_areas.map(function (w) { return w.url; });

  if (out.bundle_id && out.bundle_id.indexOf("com.kagi.") === 0) {
    try {
      out.script_url = str(Application(out.bundle_id).windows[0].currentTab.url());
    } catch (e) {
      out.script_error = String(e);
    }
  } else {
    out.script_error = "frontmost app is not Orion";
  }
  return JSON.stringify(out);
}

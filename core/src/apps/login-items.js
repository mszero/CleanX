// osascript -l JavaScript. Never use a display name or interpolate a path in script source.
function run(argv) {
    const events = Application("com.apple.systemevents");
    const items = events.loginItems;
    if (argv.length === 0) {
        return JSON.stringify(items().map(function (item) {
            let path = "";
            try { path = String(item.path() || ""); } catch (_) {}
            return {name: item.name(), path: path};
        }));
    }
    if (argv.length !== 1 || argv[0][0] !== "/") throw Error("Invalid login item path");
    const path = argv[0];
    const matches = items.whose({path: path});
    const found = matches();
    if (found.length !== 1 || String(found[0].path()) !== path) throw Error("Login item changed");
    events.delete(matches);
    if (matches().length !== 0) throw Error("Login item still present");
    return "OK";
}

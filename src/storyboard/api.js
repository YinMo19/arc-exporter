function call(id, name, args) {
    const result = JSON.parse(__host(id, name, JSON.stringify(args)));
    if ("error" in result) throw new Error(result.error);
    return result.value;
}
function controller(id) {
    if (id == null) return null;
    return new Proxy({id}, {get(target, name) {
        if (name === "id") return id;
        return (...args) => call(id, name, args.map(v => v?.id ?? v));
    }});
}
const Scene = new Proxy({}, {get(_, name) {
    return (...args) => {
        const v = call(-1, name, args);
        return /^(get|create)/i.test(name) ? controller(v) : v;
    };
}});
const register = (object, start, duration, fn) => call(-1, "register", [object.id,start,duration,fn]);
const getCombo = (...args) => call(-1, "getCombo", args);
const util = family => new Proxy({}, {get: (_,name) => (...args) => call(-1, family+"."+name,args)});
const Ease = util("ease"), Color = util("color"), Flat = util("flat");

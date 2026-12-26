// A minimal DOM for the WebUI tests: runs some of webui/js against the real templates.
const vm = require("node:vm");
const {source} = require("./ui_fixtures");

class Node {
    constructor(tag) {this.tag=tag;this.children=[];this.value="";this.checked=false;this.disabled=false;this.hidden=false;this._text="";this.writes=0;this.scrollTop=0;this.scrollHeight=0;}
    set textContent(v){this.writes++;this._text=String(v);this.children=[];}
    get textContent(){return this._text+this.children.map(n=>n.textContent).join("");}
    append(...nodes){this.children.push(...nodes);if(this.tag==="select"&&!this.value&&nodes[0])this.value=nodes[0].value;}
    replaceChildren(...nodes){this.children=[];this._text="";this.append(...nodes);}
}

/** Loads `script` into a page configured with `config`. `run` evaluates an expression in it. */
function page(script, config, fetch) {
    const html = source("index.html");
    const elements = new Map();
    const add = id => {const n = new Node(id === "action" ? "select" : "div"); elements.set(id, n); return n;};
    for (const id of ["rsk-config","workspace","page-title","context","description","mode-badge","refresh","notice"]) add(id);
    elements.get("rsk-config").textContent = JSON.stringify(config);
    for (const template of ["controller-template","server-template","maintenance-template"]) {
        // A template the page does not have yet: the test then fails on what it looks for.
        const body = html.split('<template id="' + template + '">')[1]?.split("</template>")[0] ?? "";
        add(template).content = {cloneNode() {for (const m of body.matchAll(/id="([^"]+)"/g)) add(m[1]); return new Node("fragment");}};
    }
    let interval, refreshed = false;
    const clipboard = {text:undefined, fails:false, async writeText(v) {if (this.fails) throw Error("denied"); this.text = v;}};
    // What window.confirm was asked, and what it answers.
    const dialog = {asked:[], answer:true};
    const document = {getElementById:id => elements.get(id) || null, createElement:tag => new Node(tag)};
    const context = vm.createContext({navigator:{clipboard}, setTimeout(){}, document, fetch,
        confirm(message) {dialog.asked.push(message); return dialog.answer;},
        setInterval(fn) {interval = fn;}, location:{reload() {refreshed = true;}}});
    vm.runInContext(script, context);
    return {id:id => elements.get(id), run:code => vm.runInContext(code, context),
        poll:() => interval(), refreshed:() => refreshed, clipboard, dialog};
}
const reply = (status, data) => ({status, ok:status >= 200 && status < 300, json:async () => data});
const tick = () => new Promise(resolve => setImmediate(resolve));

module.exports = {page, reply, tick};

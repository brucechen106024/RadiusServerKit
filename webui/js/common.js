"use strict";
const $ = id => document.getElementById(id);
const config = JSON.parse($("rsk-config").textContent);
const showNotice = message => {
    $("notice").textContent = message;
    $("notice").hidden = !message;
};
function mount(template, title, context, description, mode) {
    $("workspace").replaceChildren($(template).content.cloneNode(true));
    $("page-title").textContent = title;
    $("context").textContent = context;
    $("description").textContent = description;
    $("mode-badge").textContent = mode + " · " + config.version;
    document.title = "RadiusServerKit · " + title;
}
function el(tag, text, cls) {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (cls) node.className = cls;
    return node;
}
async function getJson(url, options) {
    const response = await fetch(url, options);
    if (!response.ok) throw Object.assign(Error("Request failed (" + response.status + ")"), {status:response.status});
    return response.json();
}
/** Copies exactly the shown text, and says when it cannot. */
function bindCopy(button, output) {
    button.onclick = async () => {
        try {
            await navigator.clipboard.writeText(output.textContent);
            button.textContent = "Copied";
        } catch (error) { button.textContent = "Copy failed"; }
        setTimeout(() => { button.textContent = "Copy output"; }, 1500);
    };
}

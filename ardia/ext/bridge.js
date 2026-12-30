// Lets the shared page guard (ui/guard.js) talk to haven.js
var webkit = { messageHandlers: { guard: { postMessage: why => chrome.runtime.sendMessage({ haven: why }) } } };

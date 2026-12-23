const { contextBridge, ipcRenderer } = require('electron');

const on = (channel) => (cb) => ipcRenderer.on(channel, (_e, data) => cb(data));

contextBridge.exposeInMainWorld('psalms', {
  // {psalms: [{n, title}], now: {n, title, playing}, favorites: [n]}
  data: () => ipcRenderer.invoke('psalms-data'),
  onState: on('psalms-state'),
  // the island plays it
  play: (n) => ipcRenderer.send('psalms-play', { n }),
  favorite: (n, on) => ipcRenderer.send('psalms-fav', n, !!on),
  window: (action) => ipcRenderer.send('psalms-window', action),
});

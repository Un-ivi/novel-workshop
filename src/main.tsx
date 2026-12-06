import React from 'react'
import ReactDOM from 'react-dom/client'
import App from './App'
import './index.css'
import tauriApi from './api/tauri'

// Tauri 适配层：把 invoke/listen 实现的 Api 挂到 window.api（组件零改动）
window.api = tauriApi

ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
)

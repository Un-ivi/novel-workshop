import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

// Tauri 前端构建配置：dev 端口 5174（与 tauri.conf.json devUrl 一致）
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: {
    port: 5174,
    strictPort: true,
    watch: {
      // 忽略非前端源码的文件变更，避免 dev server 误触发页面 reload：
      // - data/**：WebView2 用户数据目录（data_directory 重定向后缓存写入会高频变更）
      // - src-tauri/**：Rust 源码、target 构建产物、gen 生成配置
      ignored: [
        '**/data/**',
        '**/src-tauri/target/**',
        '**/src-tauri/gen/**',
        '**/src-tauri/**'
      ]
    }
  },
  build: {
    target: 'es2022',
    outDir: 'dist',
    emptyOutDir: true
  }
})

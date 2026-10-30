import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  server: {
    // The LAN profile serves the development UI to a phone on the same
    // network. The API remains on the computer's loopback interface and is
    // reached through this Vite proxy.
    host: true,
    port: 5173,
    proxy: {
      "/api": "http://127.0.0.1:4317",
    },
  },
});

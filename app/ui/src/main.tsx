import "@fontsource/jetbrains-mono/400.css";
import "@fontsource/manrope/400.css";
import "@fontsource/manrope/600.css";
import "@fontsource/manrope/700.css";
import "@fontsource/sora/600.css";
import "@fontsource/sora/700.css";
import "@horizon/ui/tokens.css";
import "./styles.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { HashRouter } from "react-router";
import { App } from "./App";
import { createBackend } from "./ipc";
import { playOnHover } from "./lib/playOnHover";
import { applyTextSize, applyTheme, getTextSize, getTheme } from "./lib/theme";

applyTheme(getTheme());
applyTextSize(getTextSize());
playOnHover();

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode><HashRouter><App backend={createBackend()} /></HashRouter></StrictMode>,
);

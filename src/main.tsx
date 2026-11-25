import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { ToastProvider } from "./components/ui";
import { MomentProvider } from "./components/ActionMoment";
import "@fontsource/hedvig-letters-serif/400.css";
import "@fontsource-variable/jetbrains-mono/wght.css";
import "./styles.css";
import { trackKeyboard } from "./lib/keyboard";

trackKeyboard();

const render = () =>
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <ToastProvider>
        <MomentProvider>
          <App />
        </MomentProvider>
      </ToastProvider>
    </React.StrictMode>,
  );

Promise.race([document.fonts.load('1em "Hedvig Letters Serif"'), new Promise((resolve) => setTimeout(resolve, 400))])
  .catch(() => {})
  .then(render);

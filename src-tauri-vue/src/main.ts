import { createApp } from "vue";
import App from "./App.vue";
import "./styles.css";
import "./workbench.css";
import { MetricCard, StatusPill } from "./components";

const windowMode = new URLSearchParams(window.location.search).get("window") ?? "panel";
document.documentElement.dataset.window = windowMode;
document.body.dataset.window = windowMode;

const app = createApp(App);
app.component("StatusPill", StatusPill);
app.component("MetricCard", MetricCard);
app.mount("#app");

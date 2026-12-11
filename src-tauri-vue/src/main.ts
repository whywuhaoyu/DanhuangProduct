import { createApp } from "vue";
import App from "./App.vue";
import "./styles.css";
import "./workbench.css";
// 白与墨控件采用独立命名空间，避免覆盖透明桌宠窗口。
import "./stitch.css";
import "./desktop-v4.css";
import "./styles/tokens.css";
import "./forms-v4.css";
import { MetricCard, StatusPill } from "./components";

const windowMode = new URLSearchParams(window.location.search).get("window") ?? "panel";
document.documentElement.dataset.window = windowMode;
document.body.dataset.window = windowMode;

const app = createApp(App);
app.component("StatusPill", StatusPill);
app.component("MetricCard", MetricCard);
app.mount("#app");

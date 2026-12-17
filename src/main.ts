import { createApp } from "vue";
import App from "./App.vue";
import SettingsWindow from "./windows/SettingsWindow.vue";
import "./style.css";

const RootComponent = window.location.hash === "#settings" ? SettingsWindow : App;
createApp(RootComponent).mount("#app");

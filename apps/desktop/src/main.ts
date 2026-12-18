import "@fontsource-variable/inter";
import "@fontsource-variable/geist";
import "@fontsource-variable/plus-jakarta-sans";
import "@fontsource-variable/manrope";
import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { initSegmented } from "./lib/segmented";

const instance = mount(App, { target: document.getElementById("app")! });
initSegmented();

export default instance;

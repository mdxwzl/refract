
import "@fontsource-variable/geist";
import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { initSegmented } from "./lib/segmented";

const instance = mount(App, { target: document.getElementById("app")! });
initSegmented();

export default instance;

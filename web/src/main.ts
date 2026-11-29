import { mount } from 'svelte';
import App from './App.svelte';
import { installViewport } from './lib/viewport';

installViewport();

export default mount(App, { target: document.getElementById('app')! });

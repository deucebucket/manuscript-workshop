import { mount } from 'svelte';
import './tokens.css';
import './styles/app.css';
import App from './App.svelte';
import { installViewport } from './lib/viewport';

installViewport();

export default mount(App, { target: document.getElementById('app')! });

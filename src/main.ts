import './app.css';
import { mount } from 'svelte';
import App from './App.svelte';
import { initSegKeys } from './lib/segKeys';

initSegKeys();

const app = mount(App, {
  target: document.getElementById('app')!,
});

export default app;

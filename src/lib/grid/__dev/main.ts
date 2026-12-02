import '@fontsource-variable/inter';
import '@fontsource-variable/jetbrains-mono';
import '../../../styles/tokens.css';
import '../../../styles/base.css';
import { mount } from 'svelte';
import Harness from './Harness.svelte';
mount(Harness, { target: document.getElementById('app')! });

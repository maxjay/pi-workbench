import { render } from 'solid-js/web';
import '@fontsource-variable/archivo';
import '@fontsource-variable/jetbrains-mono';
import './theme.css';
import './app.css';
import './pull.css';
import { App } from './App';
import { connect } from './daemon';
import { showText } from './state/text';
import { showTheme } from './state/theme';

// The theme picked in Settings, and how big text is, are on the page before anything is drawn.
showTheme();
showText();
void connect();
render(() => <App />, document.getElementById('root') as HTMLElement);

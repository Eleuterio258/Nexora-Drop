import '@fontsource-variable/gabarito/wght.css';
import './styles.css';
import { createRoot } from 'react-dom/client';
import { App } from './App.tsx';
import { DropClient } from './lib/client.ts';

const client = new DropClient();
// Usado só pelos testes de `test/interop.mjs`; a página já controla este objecto, por isso não abre nenhum acesso novo.
if (new URLSearchParams(location.search).has('interop')) Object.assign(window, { nexora: client });
createRoot(document.getElementById('root')!).render(<App client={client} />);

/**
 * «Prompt» (Multitasking): the templates a new prompt can start from, the ready ones and the user's
 * own (`promptTemplates` in the settings). `<...>` marks what to fill in. No dependencies: tested
 * by scripts/tests/promptAi.test.ts.
 */

export interface PromptTemplate {
  name: string;
  body: string;
}

export const READY_TEMPLATES: PromptTemplate[] = [
  {
    name: "Bug",
    body: "Correggi <cosa non funziona>.\n\n## Contesto\n\n- Dove: @<file o schermata>\n- Comportamento atteso: <...>\n- Comportamento osservato: <...> (errore, log, schermata)\n\n## Come riprodurre\n\n1. <...>\n\n## Verifica\n\n- Un test che fallisce prima della correzione e passa dopo\n- <comando o controllo a mano>\n",
  },
  {
    name: "Nuova funzione",
    body: "Aggiungi <la funzione> perché <chi la usa e a cosa serve>.\n\n## Requisiti\n\n- <...>\n\n## Fuori ambito\n\n- <cosa non fare adesso>\n\n## Verifica\n\n- <test e controlli a mano>\n- Manuale e CHANGELOG aggiornati, se servono\n",
  },
  {
    name: "Modifica o refactoring",
    body: "Cambia <cosa> in @<file> per <motivo>.\n\n## Vincoli\n\n- Il comportamento visibile non cambia, salvo <...>\n- <API, nomi o formati da non toccare>\n\n## Verifica\n\n- I test esistenti passano senza modificarli\n- <altro>\n",
  },
  {
    name: "Indagine",
    body: "Scopri perché <sintomo>. Non modificare niente: riferisci cosa hai trovato e proponi la correzione.\n\n## Contesto\n\n- Da quando: <...>\n- Dove guardare: @<file, log, tabella>\n\n## Cosa voglio sapere\n\n- La causa, con le righe di codice o di log che la mostrano\n- La correzione proposta e i rischi\n",
  },
];

/** Where the cursor goes in a new prompt from a template: on its first `<...>`, else at the end. */
export function firstPlaceholder(body: string): { from: number; to: number } {
  const m = /<[^<>\n]*>/.exec(body);
  return m ? { from: m.index, to: m.index + m[0].length } : { from: body.length, to: body.length };
}

/** The user's templates with `t` saved (a template with the same name, case ignored, replaced). */
export function withTemplate(list: PromptTemplate[], t: PromptTemplate): PromptTemplate[] {
  const name = t.name.trim();
  if (!name || !t.body.trim()) return list;
  return [...list.filter((x) => x.name.toLowerCase() !== name.toLowerCase()), { name, body: t.body }].sort((a, b) => a.name.localeCompare(b.name));
}

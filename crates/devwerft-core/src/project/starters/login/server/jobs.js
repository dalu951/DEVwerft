// Kleine Zeitsteuerung: Ein paar Aufgaben laufen nacheinander, gleich beim Start und danach immer
// wieder. Was fällig ist, steht in der Datenbank. So geht über einen Neustart nichts verloren.
const GOODBYE = 8000;

/** `jobs` bekommen ein Signal, das beim Beenden kommt. Ein Fehler hält die anderen nicht auf. */
export function startJobs(jobs, every, onFault) {
  const end = new AbortController();
  let timer = null;
  let round = null;

  async function run() {
    for (const job of jobs) {
      if (end.signal.aborted) return;
      try {
        await job(end.signal);
      } catch (error) {
        console.error(error);
        onFault(error, null);
      }
    }
    if (!end.signal.aborted) timer = setTimeout(start, every);
  }
  function start() {
    round = run();
  }
  start();

  return {
    /** Wartet kurz auf das, was sich nicht mehr abbrechen lässt. */
    async stop() {
      end.abort();
      clearTimeout(timer);
      let late;
      await Promise.race([round, new Promise((resolve) => (late = setTimeout(resolve, GOODBYE)))]);
      clearTimeout(late);
    },
  };
}

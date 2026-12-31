addEventListener("load", async () => {
    if (window !== top) return;
    const wait = ms => new Promise(done => setTimeout(done, ms));
    window.testAsk = () => { seAsk("Question", "<p>Question</p>", "Oui", false); };
    window.testRefuse = () => { document.querySelector("#seAskModal .sa-no").click(); };
    await wait(1500);
    hideWelcome();
    document.querySelectorAll("dialog[open]").forEach(dialog => dialog.close());
    const data = await launchGame("melonds", "PKLAB_TEST_ROM", "Palette");
    if (!data.ok) return;
    const detection = waitForDetection();
    await wait(500);
    document.getElementById("detectSkipBtn").click();
    await detection;
    await finishLaunch(document.createElement("div"));
});

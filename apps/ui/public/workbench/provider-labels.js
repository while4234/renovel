(() => {
  const legacyLabel = "Anthropic Messages";
  const anthropicLabel = "Custom (Anthropic Compatible)";
  const openAiLabel = "Custom (OpenAI Compatible)";

  const replaceLabels = (value) => value
    .replaceAll(legacyLabel, anthropicLabel)
    // The bundled legacy workbench only knows the provider key `custom` and
    // renders it as `Custom`. Keep that provider key for the API contract, but
    // expose the protocol meaning in the UI. Do not touch the already
    // qualified labels above.
    .replace(/\bCustom\b(?!\s*\()/g, openAiLabel);

  const replaceText = (root) => {
    if (!root) return;
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    const nodes = [];
    let node;
    while ((node = walker.nextNode())) nodes.push(node);
    for (const textNode of nodes) {
      if (!textNode.nodeValue) continue;
      const nextValue = replaceLabels(textNode.nodeValue);
      if (nextValue !== textNode.nodeValue) textNode.nodeValue = nextValue;
    }
  };

  const observe = () => replaceText(document.body);
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", observe, { once: true });
  } else {
    observe();
  }

  new MutationObserver((mutations) => {
    for (const mutation of mutations) {
      if (mutation.type === "characterData") replaceText(mutation.target.parentElement);
      for (const addedNode of mutation.addedNodes) {
        if (addedNode.nodeType === Node.ELEMENT_NODE) replaceText(addedNode);
        else if (addedNode.nodeType === Node.TEXT_NODE && addedNode.nodeValue) {
          const nextValue = replaceLabels(addedNode.nodeValue);
          if (nextValue !== addedNode.nodeValue) addedNode.nodeValue = nextValue;
        }
      }
    }
  }).observe(document.documentElement, { subtree: true, childList: true, characterData: true });
})();

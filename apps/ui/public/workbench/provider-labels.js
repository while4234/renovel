(() => {
  const legacyLabel = "Anthropic Messages";
  const displayLabel = "Custom (Anthropic Compatible)";

  const replaceText = (root) => {
    if (!root) return;
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    const nodes = [];
    let node;
    while ((node = walker.nextNode())) nodes.push(node);
    for (const textNode of nodes) {
      if (textNode.nodeValue?.includes(legacyLabel)) {
        textNode.nodeValue = textNode.nodeValue.replaceAll(legacyLabel, displayLabel);
      }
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
        else if (addedNode.nodeType === Node.TEXT_NODE && addedNode.nodeValue?.includes(legacyLabel)) {
          addedNode.nodeValue = addedNode.nodeValue.replaceAll(legacyLabel, displayLabel);
        }
      }
    }
  }).observe(document.documentElement, { subtree: true, childList: true, characterData: true });
})();

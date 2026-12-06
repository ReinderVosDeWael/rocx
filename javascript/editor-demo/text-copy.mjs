// A plaintext editing host can still contain browser-generated line blocks.
// An empty block accounts for one line; its padding BR does not add another.
// Firefox also puts a padding BR after a terminal literal newline.
export function readTextCopy(page) {
  const isBlock = node => node?.nodeName === 'DIV' || node?.nodeName === 'P';

  function read(parent) {
    let text = '', previous = '';
    const nodes = Array.from(parent.childNodes).filter(node =>
      node.nodeType === Node.ELEMENT_NODE || (node.nodeType === Node.TEXT_NODE && node.length));
    for (const [index, node] of nodes.entries()) {
      if (isBlock(node)) {
        if (previous) text += '\n';
        text += read(node);
        previous = 'block';
      } else if (node.nodeName === 'BR') {
        const next = nodes[index + 1];
        if (!next || isBlock(next)) {
          // A BR that only holds the caret at a line boundary is not text.
          previous ||= 'inline';
        } else {
          text += previous === 'block' ? '\n\n' : '\n';
          previous = 'inline';
        }
      } else {
        if (previous === 'block') text += '\n';
        text += node.nodeType === Node.TEXT_NODE ? node.data : read(node);
        previous = 'inline';
      }
    }
    return text;
  }

  return read(page);
}

'use strict';
// What an agent works on, as a picture. The first pattern that fits its name wins.
const agentIcons = [
  [/lab$/i, '<path d="M9.500 3v6.500L4 18.300A1.800 1.800 0 0 0 5.500 21h13a1.800 1.800 0 0 0 1.500-2.700L14.500 9.500V3M8 3h8M7 15.500h10"/>'],  // flask
  [/master/i, '<circle cx="12" cy="12" r="3.200"/><circle cx="12" cy="3.900" r="1.700"/><circle cx="19" cy="16" r="1.700"/><circle cx="5" cy="16" r="1.700"/><path d="M12 5.600v3.200M9.200 13.600l-2.700 1.500M14.800 13.600l2.700 1.500"/>'],  // the middle that connects the others
  [/arm64/i, '<rect x="5" y="5" width="14" height="14" rx="2.500"/><path d="M9 2.500V5M15 2.500V5M9 19v2.500M15 19v2.500M2.500 9H5M2.500 15H5M19 9h2.500M19 15h2.500"/><path d="M9 15.500 12 8.500l3 7M10 13.300h4"/>'],  // chip with an A
  [/web$|website/i, '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c3 2.6 4.2 5.6 4.2 9S15 18.400 12 21c-3-2.600-4.200-5.600-4.200-9S9 5.600 12 3Z"/>'],  // globe
  [/multiplatform/i, '<rect x="2.500" y="4" width="14" height="10" rx="1.800"/><path d="M6 18h6M9.500 14v4"/><rect x="15" y="9.500" width="6.500" height="11" rx="1.600" fill="var(--in)"/><path d="M17.700 17.800h1"/>'],  // devices
  [/forger/i, '<path d="M12 2.800 20 7.200v9.600l-8 4.400-8-4.400V7.200Z"/><path d="m4.300 7.400 7.700 4.300 7.700-4.300M12 11.700v9.200"/>'],  // block
  [/games|empires/i, '<path d="M7.500 7h9a5 5 0 0 1 4.900 4.200l.7 4.300a2.600 2.600 0 0 1-4.700 1.900L15.800 15H8.200l-1.600 2.400a2.600 2.600 0 0 1-4.700-1.900l.7-4.300A5 5 0 0 1 7.500 7Z"/><path d="M8 9.500v3M6.500 11h3M15.500 10.200h.01M17.500 12.200h.01"/>'],  // gamepad
  [/driver/i, '<rect x="6" y="6" width="12" height="12" rx="2"/><rect x="9.700" y="9.700" width="4.600" height="4.600" rx=".8"/><path d="M9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M3 15h3M18 9h3M18 15h3"/>'],  // chip
  [/gpu|graphic|nvidia/i, '<path d="M2.500 4v16"/><rect x="2.500" y="6.500" width="19" height="10" rx="1.800"/><circle cx="8.700" cy="11.500" r="2.500"/><circle cx="15.800" cy="11.500" r="2.500"/><path d="M6 16.500V19h7v-2.500"/>'],  // graphics card
  [/icon/i, '<path d="M12 3a9 9 0 1 0 0 18c1.700 0 2.200-1.200 1.600-2.400-.8-1.600.2-3.100 1.900-3.100H18a3 3 0 0 0 3-3C21 7 17 3 12 3Z"/><path d="M7.500 12h.01M9.500 7.800h.01M14.500 7.800h.01"/>'],  // palette
  [/surf|browser/i, '<path d="M2.500 17.500c4.500 0 5-12 11.500-12 4 0 6.500 3 6.500 6-1-1.600-2.700-2.200-4.200-1.600-2.800 1.100-1.300 5.600 5.200 6.100"/><path d="M2.500 20.500h19"/>'],  // wave
  [/office/i, '<path d="M6 2.800h8l5 5v13.400H6Z"/><path d="M14 2.800v5h5M9 12.500h7M9 16.500h7"/>'],  // document
  [/obs|studio$|stream/i, '<rect x="2.500" y="6" width="13" height="12" rx="2.500"/><path d="m15.500 11 6-3.500v9l-6-3.500"/><circle cx="9" cy="12" r="1.800"/>'],  // camera
  [/prep|usb|iso/i, '<rect x="6.500" y="9" width="11" height="12.200" rx="2.200"/><path d="M8.700 9V3h6.600v6M11 5.800h.01M13 5.800h.01M12 12.500v5M9.900 15.500l2.100 2 2.100-2"/>'],  // stick
  [/wiki|docs/i, '<path d="M12 6.500C10 4.800 7 4.200 3 4.500v13.500c4-.3 7 .3 9 2 2-1.700 5-2.300 9-2V4.500c-4-.3-7 .3-9 2ZM12 6.500V20"/>'],  // book
  [/clean|build/i, '<path d="m13.500 8.500-10 10 2.200 2.200 10-10"/><path d="m11 6 3.500-3h3l1 1.500 2.700 2.700-4 4-6.200-5.200Z"/>'],  // hammer
  [/code/i, '<path d="m8 6.500-5.500 5.500L8 17.500M16 6.500l5.500 5.500-5.500 5.500M13.700 4.500l-3.400 15"/>'],  // code
  [/avm|virtual/i, '<rect x="2.500" y="3.500" width="19" height="13" rx="2.200"/><rect x="7" y="7" width="10" height="6" rx="1.200"/><path d="M8 20.500h8M12 16.500v4"/>'],  // screen in a screen
  [/axe|android/i, '<rect x="6.500" y="2.500" width="11" height="19" rx="2.500"/><path d="M10.500 5h3M9.500 12.800a2.500 2.500 0 0 1 5 0v1.700h-5ZM10.300 10.700l-.8-1.200M13.700 10.700l.8-1.200"/>'],  // phone
  [/lxe|linux/i, '<rect x="2.500" y="4" width="19" height="16" rx="2.500"/><path d="m6.500 9 3.500 3-3.500 3M12.500 15.500h5"/>'],  // terminal
  [/mxe|mac/i, '<path d="M9 9V6.200A2.700 2.700 0 1 0 6.200 9H9Zm0 0h6m-6 0v6m6-6V6.200A2.700 2.700 0 1 1 17.800 9H15Zm0 0v6m0 0H9m6 0v2.800a2.700 2.700 0 1 0 2.800-2.800H15Zm-6 0v2.800A2.700 2.700 0 1 1 6.200 15H9Z"/>'],  // command key
  [/\bvs\b|visual/i, '<rect x="2.500" y="3.500" width="19" height="17" rx="2.500"/><path d="M2.500 8h19M9 11.500l-2.700 2.700L9 17M15 11.500l2.700 2.700L15 17"/>'],  // window with code
  [/wxe|windows/i, '<rect x="3" y="3" width="7.800" height="7.800" rx="1.300"/><rect x="13.200" y="3" width="7.800" height="7.800" rx="1.300"/><rect x="3" y="13.200" width="7.800" height="7.800" rx="1.300"/><rect x="13.200" y="13.200" width="7.800" height="7.800" rx="1.300"/>'],  // window
];
function agentIcon(name) {
  const found = agentIcons.find(([pattern]) => pattern.test(name));
  if (!found) return null;
  const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
  svg.setAttribute('viewBox','0 0 24 24');
  svg.innerHTML = found[1];
  return svg;
}

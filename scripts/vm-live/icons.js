'use strict';
// What an agent works on, as a picture. The first pattern that fits its name wins.
const agentIcons = [
  [/lab$/i, '<path d="M9.500 3v6.500L4 18.300A1.800 1.800 0 0 0 5.500 21h13a1.800 1.800 0 0 0 1.500-2.700L14.500 9.500V3M8 3h8M7 15.500h10"/>'],  // flask
  [/master|manager/i, '<circle cx="12" cy="12" r="3.200"/><circle cx="12" cy="3.900" r="1.700"/><circle cx="19" cy="16" r="1.700"/><circle cx="5" cy="16" r="1.700"/><path d="M12 5.600v3.200M9.200 13.600l-2.700 1.500M14.800 13.600l2.700 1.500"/>'],  // the middle that connects the others
  [/arm64/i, '<rect x="5" y="5" width="14" height="14" rx="2.500"/><path d="M9 2.500V5M15 2.500V5M9 19v2.500M15 19v2.500M2.500 9H5M2.500 15H5M19 9h2.500M19 15h2.500"/><path d="M9 15.500 12 8.500l3 7M10 13.300h4"/>'],  // chip with an A
  [/web$|website/i, '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c3 2.6 4.2 5.6 4.2 9S15 18.400 12 21c-3-2.600-4.200-5.600-4.200-9S9 5.600 12 3Z"/>'],  // globe
  [/multiplatform/i, '<rect x="2.500" y="4" width="14" height="10" rx="1.800"/><path d="M6 18h6M9.500 14v4"/><rect x="15" y="9.500" width="6.500" height="11" rx="1.600" fill="var(--in)"/><path d="M17.700 17.800h1"/>'],  // devices
  [/forger/i, '<path d="M12 2.800 20 7.200v9.600l-8 4.400-8-4.400V7.200Z"/><path d="m4.300 7.400 7.700 4.300 7.700-4.300M12 11.700v9.200"/>'],  // block
  [/games|empires/i, '<path d="M7.500 7h9a5 5 0 0 1 4.900 4.200l.7 4.300a2.600 2.600 0 0 1-4.700 1.900L15.800 15H8.200l-1.600 2.400a2.600 2.600 0 0 1-4.700-1.900l.7-4.300A5 5 0 0 1 7.500 7Z"/><path d="M8 9.500v3M6.500 11h3M15.500 10.200h.01M17.500 12.200h.01"/>'],  // gamepad
  [/review|test/i, '<circle cx="10.500" cy="10.500" r="6.700"/><path d="m15.500 15.500 5.500 5.500M7.500 10.700l2.200 2.200 3.900-4.300"/>'],  // magnifier with a tick
  [/energ|power|akku/i, '<rect x="2.500" y="7" width="16.500" height="10" rx="2.500"/><path d="M21.500 10.500v3M11.500 8.800 8.500 12.300h4l-3 3.200"/>'],  // battery with a bolt
  [/net[sz]w|network/i, '<rect x="9" y="2.800" width="6" height="5" rx="1.300"/><rect x="2.500" y="16.200" width="6" height="5" rx="1.300"/><rect x="15.500" y="16.200" width="6" height="5" rx="1.300"/><path d="M12 7.800V12M5.500 16.200V12h13v4.200"/>'],  // computers on one line
  [/stimm|voice|audio/i, '<rect x="9" y="2.500" width="6" height="11.500" rx="3"/><path d="M5.500 11.500a6.500 6.500 0 0 0 13 0M12 18v3.500M8.500 21.500h7"/>'],  // microphone
  [/^(?:anyos )?claude 2$/i, '<path d="M9 9V6.200A2.700 2.700 0 1 0 6.200 9H9Zm0 0h6m-6 0v6m6-6V6.200A2.700 2.700 0 1 1 17.800 9H15Zm0 0v6m0 0H9m6 0v2.800a2.700 2.700 0 1 0 2.800-2.800H15Zm-6 0v2.800A2.700 2.700 0 1 1 6.200 15H9Z"/>'],  // works on the programs of the Mac
  [/kernel/i, '<circle cx="12" cy="12" r="3"/><path d="M12 2.500c5 0 9.500 4 9.500 9.500s-4.500 9.500-9.500 9.500S2.500 17.500 2.500 12 7 2.500 12 2.500Z"/><path d="M12 2.500V9M12 15v6.500M2.500 12H9M15 12h6.500"/>'],  // core
  [/tools?$/i, '<path d="M14.500 6.200a4.300 4.300 0 0 1 5.600-3l-2.900 2.900.6 1.900 1.900.6 2.500-2.500a4.300 4.300 0 0 1-5.600 5.400L8 20.200a2.300 2.300 0 0 1-3.300-3.300l8.700-8.600a4.300 4.300 0 0 1 1.100-2.100Z"/>'],  // spanner
  [/driver/i, '<rect x="6" y="6" width="12" height="12" rx="2"/><rect x="9.700" y="9.700" width="4.600" height="4.600" rx=".8"/><path d="M9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M3 15h3M18 9h3M18 15h3"/>'],  // chip
  [/gpu|graphic|nvidia/i, '<path d="M2.500 4v16"/><rect x="2.500" y="6.500" width="19" height="10" rx="1.800"/><circle cx="8.700" cy="11.500" r="2.500"/><circle cx="15.800" cy="11.500" r="2.500"/><path d="M6 16.500V19h7v-2.500"/>'],  // graphics card
  [/icon/i, '<path d="M12 3a9 9 0 1 0 0 18c1.700 0 2.200-1.200 1.600-2.400-.8-1.600.2-3.100 1.900-3.100H18a3 3 0 0 0 3-3C21 7 17 3 12 3Z"/><path d="M7.500 12h.01M9.500 7.800h.01M14.500 7.800h.01"/>'],  // palette
  [/surf|browser/i, '<path d="M2.500 17.500c4.500 0 5-12 11.500-12 4 0 6.500 3 6.500 6-1-1.600-2.700-2.200-4.200-1.600-2.800 1.100-1.300 5.600 5.200 6.100"/><path d="M2.500 20.500h19"/>'],  // wave
  [/office/i, '<path d="M6 2.800h8l5 5v13.400H6Z"/><path d="M14 2.800v5h5M9 12.500h7M9 16.500h7"/>'],  // document
  [/obs|studio$|stream/i, '<rect x="2.500" y="6" width="13" height="12" rx="2.500"/><path d="m15.500 11 6-3.500v9l-6-3.500"/><circle cx="9" cy="12" r="1.800"/>'],  // camera
  [/prep|usb|iso/i, '<rect x="6.500" y="9" width="11" height="12.200" rx="2.200"/><path d="M8.700 9V3h6.600v6M11 5.800h.01M13 5.800h.01M12 12.500v5M9.900 15.500l2.100 2 2.100-2"/>'],  // stick
  [/wiki|docs/i, '<path d="M12 6.500C10 4.800 7 4.200 3 4.500v13.500c4-.3 7 .3 9 2 2-1.700 5-2.300 9-2V4.500c-4-.3-7 .3-9 2ZM12 6.500V20"/>'],  // book
  [/clean|build/i, '<path d="m13.500 8.500-10 10 2.200 2.200 10-10"/><path d="m11 6 3.500-3h3l1 1.500 2.700 2.700-4 4-6.200-5.200Z"/>'],  // hammer
  [/code(?!x)/i, '<path d="m8 6.500-5.500 5.500L8 17.500M16 6.500l5.500 5.500-5.500 5.500M13.700 4.500l-3.400 15"/>'],  // code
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

// Whose model works there: the marks of Claude and of ChatGPT
const teamMarks = {
  claude: ['Claude','<path d="M14.18 12.31L22.69 13.50M13.67 13.43L19.28 18.26M12.63 14.11L15.20 22.73M11.39 14.11L9.23 21.61M10.34 13.45L3.87 19.11M9.82 12.33L2.51 13.42M9.99 11.10L1.78 7.41M10.80 10.16L6.54 3.62M11.98 9.80L11.92 1.20M13.18 10.14L17.13 3.89M13.99 11.07L22.15 7.27" fill="none" stroke="#e08663" stroke-width="2.600" stroke-linecap="round"/>'],
  codex: ['Codex','<path d="M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z" fill="#f5f6fb" stroke="none"/>'],
};
teamMarks.claude2 = ['Claude 2',teamMarks.claude[1]];
teamMarks.claude3 = ['Claude 3',teamMarks.claude[1]];
function teamName(team) {
  return (teamMarks[team] || teamMarks.claude)[0];
}
function teamMark(team) {
  const [name, drawing] = teamMarks[team] || teamMarks.claude;
  const el = document.createElement('span');
  el.className = 'mark';
  el.dataset.team = team;
  el.title = name;
  el.innerHTML = '<svg viewBox="0 0 24 24">'+drawing+'</svg>';
  return el;
}

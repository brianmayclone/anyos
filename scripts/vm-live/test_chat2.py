"""Both Claude profiles with synthetic transcripts and no real home directory."""
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import chat
from test_chat import entry, picture


class TwoProfiles(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        home = Path(work.name)
        mock_home = patch.object(Path, 'home', return_value=home)
        mock_home.start()
        self.addCleanup(mock_home.stop)
        self.first = home / '.claude/projects/-dev-anyos'
        self.second = home / 'Development/claude-zwei/projects/-dev-anyos'
        self.first.mkdir(parents=True)
        self.talk = chat.Chat(lambda: chat.transcripts(Path('/dev/anyos')))

    def test_discovery(self):
        self.talk.update()
        self.assertEqual(self.talk.page()['agents'], [])
        for name in ('-dev-anyos-tools', '-dev-anyosother', '-dev-other'):
            folder = self.second.parent / name
            folder.mkdir(parents=True)
            (folder / 'test.jsonl').write_text(entry('assistant', [dict(type='text', text=name)], 1))
        self.talk.update()
        agent, = self.talk.page()['agents']
        self.assertEqual((agent['team'], agent['said']), ('claude2', '-dev-anyos-tools'))

    def test_matching_transcript_names(self):
        self.second.mkdir(parents=True)
        for folder, text, n in [(self.first, 'First?', 3), (self.second, 'Second?', 1)]:
            answer = json.loads(entry('assistant', [dict(type='text', text=text)], n))
            answer['uuid'] = 'same'
            answer['message']['stop_reason'] = 'end_turn'
            (folder / 'same.jsonl').write_text(
                json.dumps(answer, separators=(',', ':')) + '\n' + picture(4))
        self.talk.update()
        first, second = [self.talk.sessions[f / 'same.jsonl'] for f in (self.first, self.second)]
        self.assertEqual((first.team, second.team), ('claude', 'claude2'))
        self.assertNotEqual(first.place, second.place)
        self.assertNotEqual(first.id, second.id)
        self.assertEqual(first.id, hashlib.sha256(b'same.jsonl').hexdigest()[:10])
        messages = self.talk.page()['messages']
        self.assertEqual([m['text'] for m in messages if 'text' in m], ['Second?', 'First?'])
        pictures = self.talk.looked_at()
        self.assertEqual(pictures[first.id][1], hashlib.sha256(b'u4/t1/0').hexdigest()[:20])
        self.assertNotEqual(pictures[first.id], pictures[second.id])
        for session in (first, second):
            message, image = self.talk.page(agent=session.id)['messages']
            self.assertEqual(message['text'], session.question['text'])
            self.assertIs(self.talk.asked(session.question['id'])[0], session)
            self.assertEqual(self.talk.picture(image['picture'])[1], 'image/png')
            self.assertEqual(self.talk.pictures[image['picture']][0], session.path)
        with second.path.open('a') as out:
            out.write(entry('user', 'private reply', 5))
        self.talk.update(look=False)
        self.assertIsNone(second.question)
        self.assertEqual(self.talk.questions(), [first.question])
        self.assertEqual(self.talk.page()['messages'], messages)


if __name__ == '__main__':
    unittest.main()

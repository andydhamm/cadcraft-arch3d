# An opening drags along its wall: the preview is reported mid-drag and the model waits for the release; the door
# snaps to 0.05 m steps and to the wall's centre; Escape cancels; one undo restores; it stops at the next opening and
# at the wall's end; a drop far off the wall is refused with a sentence.
# needs: p28-driver-drag, p28-ui-arch-drag, p28-drag-kind-opening
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p28lib.inc')).read())

OPEN = ARCH(openings=True)
s = Script()
s.add(house())
s.add([{'run': 'door', 'params': {'wall': 'w0', 'offset': 3.0, 'width': 0.9}},
       {'run': 'window', 'params': {'wall': 'w0', 'offset': 6.0, 'width': 1.0}}] + idle())
s.add(OPEN, 'start')
s.add({'drag': [11, 5], 'to': [[11.3, 5.1], [11.52, 5.3]], 'hold': True})
s.add(INSPECT, 'mid')
s.add(OPEN, 'midmodel')
s.add(RELEASE)
s.add(INSPECT, 'after')
s.add(OPEN, 'moved')
s.add(UNDO)
s.add(OPEN, 'undone')
s.add({'drag': [11, 5], 'to': [[12.04, 5.0]]})
s.add(OPEN, 'centre')
s.add([{'drag': [12, 5], 'to': [[13, 5]], 'hold': True}, ESC])
s.add(INSPECT, 'esc')
s.add(RELEASE)
s.add(OPEN, 'escaped')
s.add({'drag': [12, 5], 'to': [[15, 5]]})
s.add(OPEN, 'blocked')
s.add({'drag': [14, 5], 'to': [[16, 5]]})
s.add(OPEN, 'atend')
s.add({'drag': [12.8, 5], 'to': [[12.8, 7], [12.8, 9]]})
s.add(INSPECT, 'refused')
s.add(STATE, 'cmd')
s.add(OPEN, 'kept')
s.run('dragging openings')


def off(mark, oid='o0'):
    return num(row(s.get(mark), 'openings', oid).get('offset'), oid + ' offset at ' + mark)


near(off('start'), 3.0, 1e-9, 'the door starts at offset 3.0')
d = dragging(s.get('mid'), 'o0', 'opening', 'body', 'door mid-drag')
p = d['preview']
near(p.get('offset'), 3.5, 1e-6, 'the preview offset after 0.52 m along the wall (0.05 m steps)')
near(p.get('toStart'), 3.05, 1e-6, 'the preview distance from the door to the wall start')
near(p.get('toEnd'), 4.05, 1e-6, 'the preview distance from the door to the wall end')
if d.get('snap') != 'step':
    fail('the preview must say it snapped to a step, got ' + json.dumps(d.get('snap')))
near(off('midmodel'), 3.0, 1e-9, 'the model must not change before the release')
no_drag(s.get('after'), 'after the release')
last(s.get('after'), 'o0', True, 'after the release')
near(off('moved'), 3.5, 1e-6, 'the door after the drop')
near(off('undone'), 3.0, 1e-9, 'one undo must restore the door')
near(off('centre'), 4.0, 1e-6, 'a drop 0.04 m from the wall centre snaps to the centre')
no_drag(s.get('esc'), 'after Escape mid-drag')
near(off('escaped'), 4.0, 1e-9, 'Escape mid-drag must leave the door where it was')
b = off('blocked')
if not (4.5 <= b <= 5.05 + 1e-6):
    fail('dragged onto the window (5.5 to 6.5) the 0.9 m door must stop before it, offset 4.5 to 5.05, got ' + str(b))
near(off('blocked', 'o1'), 6.0, 1e-9, 'the window must not move when the door is dragged at it')
e = off('atend', 'o1')
if not (7.0 <= e <= 7.5 + 1e-6):
    fail('dragged to the wall end the 1.0 m window must stop at the end, offset 7.0 to 7.5, got ' + str(e))
ld = last(s.get('refused'), 'o0', False, 'a drop 4 m off the wall')
say = ld.get('refused')
if not isinstance(say, str) or len(say) < 8 or 'invalid parameters' in say or not say.rstrip().endswith('.'):
    fail('a refused drop must give a sentence, got ' + json.dumps(say))
if say not in json.dumps(ok(s.r, s.at['cmd'], 'cmdline.state'), ensure_ascii=False):
    fail('the refusal sentence must show in the command line: ' + say)
near(off('kept'), b, 1e-9, 'a refused drop must snap the door back')
print('PASS')
